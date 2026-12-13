import UIKit

/// What runs outside the core; tests put their own in place.
struct Services {
    var modelReady: () -> Bool = { AppleModel.isReady }
    var model: (_ instructions: String) -> any CardModel = { AppleModel(instructions: $0) }
    var transcribe: (URL) async throws -> String = { try await Speech.shared.transcribe($0) }
    var readPicture: (URL) async throws -> String = { try await ScreenText.read($0) }
    /// `new`: one has been set, which needs the permission to notify.
    var remindersChanged: @MainActor (_ core: Core, _ new: Bool) async -> Void = { core, new in
        if new { await Notifications.allow(core) } else { Notifications.update(core) }
    }
}

/// Makes the cards, one note at a time.
@MainActor
final class Processor {
    /// Failures that end when the model is there; `Stack.activate` queues the notes again.
    nonisolated static let modelMissing = "model unavailable"
    nonisolated static let speechMissing = "speech model missing"

    /// Kept with what was read or heard while the model was missing; `Stack.activate` runs it again.
    nonisolated static let noModel = "none"

    private unowned let stack: Stack
    private let services: Services
    private var core: Core { stack.core }
    private var running: Task<Void, Never>?

    init(stack: Stack, services: Services) {
        self.stack = stack
        self.services = services
    }

    func wake() {
        guard running == nil else { return }
        // Some more seconds if the user leaves right after a capture.
        let background = UIApplication.shared.beginBackgroundTask()
        running = Task {
            await runAll()
            await Speech.shared.unload()
            running = nil
            UIApplication.shared.endBackgroundTask(background)
            if let wait = try? core.ask("next_retry", as: Double.self) {
                try? await Task.sleep(for: .seconds(wait + 0.5))
                wake()
            }
        }
    }

    /// Until no note is waiting.
    func runAll() async {
        while let claimed = try? core.ask("claim", as: Claimed.self) {
            stack.reload()
            await run(claimed)
            stack.reload()
        }
    }

    private func run(_ claimed: Claimed) async {
        let job = claimed.job
        do {
            var transcript: String?
            var pictureText: String?
            let file = job.attachmentPath.map { stack.files.appending(path: $0) }
            switch job.kind {
            case .text: break
            case .audio: transcript = try await services.transcribe(file!)
            case .screenshot: pictureText = try await services.readPicture(file!)
            }
            // The text in a picture is not the user's, it asks for no reminder.
            if let words = transcript ?? job.contentText { await remind(job, words) }
            let card = try await card(for: claimed, transcript: transcript, pictureText: pictureText)
            let noCard = Card(imageText: pictureText ?? "")
            try core.run("complete", ["job": job, "card": card ?? noCard, "transcript": transcript, "model": card == nil ? Self.noModel : "apple"])
        } catch {
            let retry = !(error is MissingModel)
            print("job \(job.id): \(error)")
            try? core.run("fail", ["job": job, "error": error.localizedDescription, "retry": retry])
        }
        await services.remindersChanged(core, false)
    }

    /// Without a card the note shows its own words. nil: there will be one when the model is there.
    private func card(for claimed: Claimed, transcript: String?, pictureText: String?) async throws -> Card? {
        let job = claimed.job
        let none = Card(imageText: pictureText ?? "")
        let about: [String: (any Encodable)?] = ["job": job, "transcript": transcript, "picture_text": pictureText]
        let words = [transcript, job.contentText, pictureText].compactMap { $0 }.first { !$0.isEmpty } ?? ""
        guard !words.isEmpty,
              let question = try core.ask("ask_card", about.merging(["fallback_lang": "English", "language": AppleModel.language(of: words)]) { $1 }, as: Question.self),
              !question.cyrillic
        else { return none }
        guard services.modelReady() else {
            if job.kind != .text { return nil }
            throw MissingModel(Self.modelMissing)
        }

        struct Checked: Decodable {
            var card: Card?
            var again: String?
        }
        do {
            let model = services.model(question.system)
            var answer = try await model.card(question.user)
            for retried in [false, true] {
                let checked = try core.ask("check_card", about.merging(["answer": answer, "retried": retried]) { $1 }, as: Checked.self)
                if let card = checked?.card { return card }
                answer = try await model.card(checked?.again ?? "")
            }
            return none
        } catch {
            print("no card: \(error)")
            // What has been read or heard is worth keeping without a card.
            if AppleModel.isFinal(error) || (job.kind != .text && !claimed.canRetry) { return none }
            throw CoreError(message: Self.modelMissing)
        }
    }

    /// A failure here only costs the reminder, not the card.
    private func remind(_ job: Job, _ words: String) async {
        do {
            guard services.modelReady(), let question = try core.ask("ask_reminder", ["text": words], as: Question.self), !question.cyrillic
            else { return }
            let answer = try await services.model(question.system).reminder(question.user)
            let set = try core.ask("check_reminder", ["id": job.itemId, "text": words, "answer": answer], as: Bool.self)
            if set == true {
                stack.reload()
                await services.remindersChanged(core, true)
            }
        } catch {
            print("no reminder: \(error)")
        }
    }
}

struct MissingModel: LocalizedError {
    var message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}

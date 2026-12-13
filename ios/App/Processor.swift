import UIKit

/// What runs outside the core; tests put their own in place.
struct Services {
    var modelReady: @MainActor (CardModelChoice) -> Bool = { $0.isReady }
    var model: @MainActor (CardModelChoice, Question) async -> any CardModel = { choice, question in
        guard let file = choice.file else { return AppleModel(instructions: question.system) }
        // Both models at once do not fit into the memory of a phone.
        await Speech.shared.unload()
        return QwenModel(file: file.url, question: question)
    }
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

    /// Kept instead of the name of the model while it was missing; `Stack.activate` runs the note again.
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
        running = Task { [stack] in
            defer { withExtendedLifetime(stack) {} }
            await runAll()
            await Speech.shared.unload()
            await Qwen.shared.unload()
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
        while stack.model.canRunNow, let claimed = try? core.ask("claim", as: Claimed.self) {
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
            let (card, model) = try await card(for: claimed, transcript: transcript, pictureText: pictureText)
            try core.run("complete", ["job": job, "card": card, "transcript": transcript, "model": model])
        } catch {
            let retry = !(error is MissingModel)
            print("job \(job.id): \(error)")
            try? core.run("fail", ["job": job, "error": error.localizedDescription, "retry": retry])
        }
        await services.remindersChanged(core, false)
    }

    /// The card and the name of its model. Without a card the note shows its own words.
    private func card(for claimed: Claimed, transcript: String?, pictureText: String?) async throws -> (Card, model: String) {
        let job = claimed.job
        let choice = stack.model
        let none = Card(imageText: pictureText ?? "")
        let about: [String: (any Encodable)?] = ["job": job, "transcript": transcript, "picture_text": pictureText]
        let words = [transcript, job.contentText, pictureText].compactMap { $0 }.first { !$0.isEmpty } ?? ""
        guard !words.isEmpty,
              let question = try core.ask("ask_card", about.merging(["fallback_lang": "English", "language": AppleModel.language(of: words)]) { $1 }, as: Question.self)
        else { return (none, choice.rawValue) }
        if choice == .apple, AppleModel.unknownLanguage(of: words) != nil { return (none, choice.rawValue) }
        guard services.modelReady(choice) else {
            // What has been read or heard is worth keeping.
            if job.kind != .text { return (none, Self.noModel) }
            throw MissingModel(Self.modelMissing)
        }

        struct Checked: Decodable {
            var card: Card?
            var again: String?
        }
        do {
            let model = await services.model(choice, question)
            var answer = try await model.card(question.user)
            for retried in [false, true] {
                let checked = try core.ask("check_card", about.merging(["answer": answer, "retried": retried]) { $1 }, as: Checked.self)
                if let card = checked?.card { return (card, choice.rawValue) }
                answer = try await model.card(checked?.again ?? "")
            }
            return (none, choice.rawValue)
        } catch {
            print("no card: \(error)")
            // What has been read or heard is worth keeping without a card.
            if AppleModel.isFinal(error) || (job.kind != .text && !claimed.canRetry) { return (none, choice.rawValue) }
            throw CoreError(message: Self.modelMissing)
        }
    }

    /// A failure here only costs the reminder, not the card.
    private func remind(_ job: Job, _ words: String) async {
        do {
            let choice = stack.model
            guard services.modelReady(choice), choice != .apple || AppleModel.unknownLanguage(of: words) == nil,
                  let question = try core.ask("ask_reminder", ["text": words, "model": choice.family], as: Question.self)
            else { return }
            let answer = try await services.model(choice, question).reminder(question.user)
            let set = try core.ask("check_reminder", ["id": job.itemId, "text": words, "answer": answer, "model": choice.family], as: Bool.self)
            if set == true {
                stack.reload()
                // Not waited for: the question about notifications must not hold up the card.
                Task { [services, core] in await services.remindersChanged(core, true) }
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

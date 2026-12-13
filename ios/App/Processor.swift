import UIKit

/// Makes the cards, one note at a time.
@MainActor
final class Processor {
    /// Failures that end when the model is there; `Stack.activate` queues the notes again.
    nonisolated static let modelMissing = "model unavailable"
    nonisolated static let speechMissing = "speech model missing"

    /// As in crates/mobile.
    private static let maxAttempts = 3

    private unowned let stack: Stack
    private var core: Core { stack.core }
    private var running: Task<Void, Never>?

    init(stack: Stack) { self.stack = stack }

    func wake() {
        guard running == nil else { return }
        // Some more seconds if the user leaves right after a capture.
        let background = UIApplication.shared.beginBackgroundTask()
        running = Task {
            while let job = try? core.ask("claim", as: Job.self) {
                stack.reload()
                await run(job)
                stack.reload()
            }
            await Speech.shared.unload()
            running = nil
            UIApplication.shared.endBackgroundTask(background)
            if let wait = try? core.ask("next_retry", as: Double.self) {
                try? await Task.sleep(for: .seconds(wait + 0.5))
                wake()
            }
        }
    }

    private func run(_ job: Job) async {
        do {
            var transcript: String?
            var pictureText: String?
            let file = job.attachmentPath.map { stack.files.appending(path: $0) }
            switch job.kind {
            case .text: break
            case .audio: transcript = try await Speech.shared.transcribe(file!)
            case .screenshot: pictureText = try await ScreenText.read(file!)
            }
            // The text in a picture is not the user's, it asks for no reminder.
            if let words = transcript ?? job.contentText { await remind(job, words) }
            let card = try await card(for: job, transcript: transcript, pictureText: pictureText)
            try core.run("complete", ["job": job, "card": card, "transcript": transcript, "model": "apple"])
        } catch {
            let retry = !(error is MissingModel)
            print("job \(job.id): \(error)")
            try? core.run("fail", ["job": job, "error": error.localizedDescription, "retry": retry])
        }
        Notifications.update(core)
    }

    /// Without a card the note shows its own words.
    private func card(for job: Job, transcript: String?, pictureText: String?) async throws -> Card {
        let none = Card(imageText: pictureText ?? "")
        let about: [String: (any Encodable)?] = ["job": job, "transcript": transcript, "picture_text": pictureText]
        let words = [transcript, job.contentText, pictureText].compactMap { $0 }.first { !$0.isEmpty } ?? ""
        guard !words.isEmpty,
              let question = try core.ask("ask_card", about.merging(["fallback_lang": "English", "language": AppleModel.language(of: words)]) { $1 }, as: Question.self),
              !question.cyrillic
        else { return none }
        guard AppleModel.isReady else {
            if job.kind != .text { return none }
            throw MissingModel(Self.modelMissing)
        }

        struct Checked: Decodable {
            var card: Card?
            var again: String?
        }
        do {
            let model = AppleModel(instructions: question.system)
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
            if AppleModel.isFinal(error) || (job.kind != .text && job.attempts + 1 >= Self.maxAttempts) { return none }
            throw CoreError(message: Self.modelMissing)
        }
    }

    /// A failure here only costs the reminder, not the card.
    private func remind(_ job: Job, _ words: String) async {
        do {
            guard AppleModel.isReady, let question = try core.ask("ask_reminder", ["text": words], as: Question.self), !question.cyrillic
            else { return }
            let answer = try await AppleModel(instructions: question.system).reminder(question.user)
            let set = try core.ask("check_reminder", ["id": job.itemId, "text": words, "answer": answer], as: Bool.self)
            if set == true {
                stack.reload()
                await Notifications.allow(core)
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

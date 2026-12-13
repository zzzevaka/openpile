#if os(iOS)
import UIKit
#else
import Foundation
#endif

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
    /// A failure that ends when Apple Intelligence is there; `Stack.activate` queues the notes again.
    nonisolated static let modelMissing = "model unavailable"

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
        #if os(iOS)
        let background = UIApplication.shared.beginBackgroundTask()
        #endif
        running = Task { [stack] in
            defer { withExtendedLifetime(stack) {} }
            await runAll()
            await Speech.shared.unload()
            running = nil
            #if os(iOS)
            UIApplication.shared.endBackgroundTask(background)
            #endif
            if let wait = try? core.ask("next_retry", as: Double.self) {
                try? await Task.sleep(for: .seconds(wait + 0.5))
                wake()
            }
        }
    }

    /// Until no note is waiting.
    func runAll() async {
        while let job = try? core.ask("claim", as: Job.self) {
            stack.reload()
            await run(job)
            stack.reload()
        }
    }

    private func run(_ claimed: Job) async {
        var job = claimed
        do {
            for (i, a) in job.attachments.enumerated() where a.text == nil {
                guard let file = stack.url(of: a) else { continue }
                let text = try await a.kind == .audio ? services.transcribe(file) : services.readPicture(file)
                job.attachments[i].text = text
                // At once: worth keeping even if no card can be made.
                try core.run("recognized", ["id": a.id, "text": text])
                if a.kind == .audio { stack.reload() }
            }
            let words = try core.ask("words", ["job": job], as: Words.self) ?? Words(own: "", pictures: "")
            // The text in a picture is not the user's, it asks for no reminder.
            await remind(job, words.own)
            try core.run("complete", ["job": job, "card": try await card(for: job, words)])
        } catch {
            let retry = !(error is MissingModel)
            print("job \(job.id): \(error)")
            try? core.run("fail", ["job": job, "error": error.localizedDescription, "retry": retry])
        }
        await services.remindersChanged(core, false)
    }

    private struct Words: Decodable {
        var own: String
        var pictures: String
    }

    /// An empty card leaves the note as it is.
    private func card(for job: Job, _ found: Words) async throws -> Card {
        let words = found.own.isEmpty ? found.pictures : found.own
        guard !words.isEmpty, AppleModel.knowsLanguage(of: words),
              let question = try core.ask("ask_card", ["job": job, "fallback_lang": "English", "language": AppleModel.language(of: words)], as: Question.self)
        else { return Card() }
        guard services.modelReady() else { throw MissingModel(Self.modelMissing) }

        struct Checked: Decodable {
            var card: Card?
            var again: String?
        }
        do {
            let model = services.model(question.system)
            var answer = try await model.card(question.user)
            for retried in [false, true] {
                let checked = try core.ask("check_card", ["job": job, "answer": answer, "retried": retried], as: Checked.self)
                if let card = checked?.card { return card }
                answer = try await model.card(checked?.again ?? "")
            }
            return Card()
        } catch {
            print("no card: \(error)")
            if AppleModel.isFinal(error) { return Card() }
            throw CoreError(message: Self.modelMissing)
        }
    }

    /// A failure here only costs the reminder, not the card.
    private func remind(_ job: Job, _ words: String) async {
        do {
            guard services.modelReady(), AppleModel.knowsLanguage(of: words),
                  let question = try core.ask("ask_reminder", ["text": words], as: Question.self)
            else { return }
            let answer = try await services.model(question.system).reminder(question.user)
            let set = try core.ask("check_reminder", ["id": job.itemId, "text": words, "answer": answer], as: Bool.self)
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

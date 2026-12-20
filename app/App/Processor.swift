#if os(iOS)
import UIKit
#else
import Foundation
#endif

/// What the tests put their own in place of.
struct Services {
    var modelReady: () -> Bool = { AppleModel.isReady }
    var model: (_ instructions: String) -> any CardModel = { AppleModel(instructions: $0) }
    var transcribe: (URL) async throws -> String = { try await Speech.shared.transcribe($0) }
    var readPicture: (URL) async throws -> String = { try await ScreenText.read($0) }
    /// `new`: one has been set, which needs the permission to notify.
    var remindersChanged: @MainActor (_ storage: Storage, _ new: Bool) async -> Void = { storage, new in
        if new { await Notifications.allow(storage) } else { await Notifications.update(storage) }
    }
}

/// Makes the cards, one note at a time.
@MainActor
final class Processor {
    /// A failure that ends when Apple Intelligence is there; `Stack.activate` queues the notes again.
    nonisolated static let modelMissing = "model unavailable"

    private unowned let stack: Stack
    private let services: Services
    private var storage: Storage { stack.storage }
    private var running: Task<Void, Never>?
    #if os(iOS)
    private var background = UIBackgroundTaskIdentifier.invalid
    #endif

    init(stack: Stack, services: Services) {
        self.stack = stack
        self.services = services
    }

    func wake() {
        guard running == nil else { return }
        // Some more seconds if the user leaves right after a capture.
        #if os(iOS)
        background = UIApplication.shared.beginBackgroundTask { [weak self] in
            // The app pauses now and goes on when it is opened. Without a word it would be ended.
            MainActor.assumeIsolated { self?.endBackground() }
        }
        #endif
        running = Task { [stack] in
            defer { withExtendedLifetime(stack) {} }
            await runAll()
            await Speech.shared.unload()
            running = nil
            #if os(iOS)
            endBackground()
            #endif
            if let retry = try? storage.nextRetry() {
                try? await Task.sleep(for: .seconds(max(0, retry.timeIntervalSinceNow) + 0.5))
                wake()
            }
        }
    }

    #if os(iOS)
    private func endBackground() {
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }
    #endif

    /// Until no note is waiting.
    func runAll() async {
        while let job = try? storage.claim() {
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
                try storage.setText(of: a.id, to: text)
                if a.kind == .audio { stack.reload() }
            }
            // The text in a picture is not the user's, it asks for no reminder.
            await remind(job)
            try storage.complete(job, try await card(for: job))
        } catch {
            let retry = !(error is MissingModel)
            print("job \(job.id): \(error)")
            try? storage.fail(job, error.localizedDescription, retry: retry)
        }
        await services.remindersChanged(storage, false)
    }

    /// An empty card leaves the note as it is.
    private func card(for job: Job) async throws -> Card {
        let words = job.ownWords.isEmpty ? job.pictureText : job.ownWords
        guard !words.isEmpty, NoteLanguage.isKnown(words) else { return Card() }
        guard services.modelReady() else { throw MissingModel(Self.modelMissing) }
        do {
            let question = Prompts.card(for: job, tags: try storage.tags().map(\.name))
            let model = services.model(question.system)
            var message = question.user
            for retried in [false, true] {
                switch try Prompts.check(try await model.card(message), for: job, retried: retried) {
                case .keep(let card): return card
                case .askAgain(let again): message = again
                }
            }
            return Card()
        } catch {
            print("no card: \(error)")
            if AppleModel.isFinal(error) { return Card() }
            throw CoreError(message: Self.modelMissing)
        }
    }

    /// A failure here only costs the reminder, not the card.
    private func remind(_ job: Job) async {
        do {
            let words = job.ownWords
            guard services.modelReady(), NoteLanguage.isKnown(words), let question = Prompts.reminder(words) else { return }
            let answer = try await services.model(question.system).reminder(question.user)
            if try storage.remind(job.item, as: Spoken(try Prompts.parse(answer, as: Spoken.Answer.self), in: words)) {
                stack.reload()
                // Not waited for: the question about notifications must not hold up the card.
                Task { [services, storage] in await services.remindersChanged(storage, true) }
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

import Foundation
import Testing
@testable import PutOnStack

/// Answers from a script, and keeps what it has been asked.
@MainActor
final class FakeModel: CardModel {
    var cards: [Result<String, any Error>] = []
    var reminder = ""
    private(set) var asked: [String] = []

    func card(_ message: String) async throws -> String {
        asked.append(message)
        return try cards.isEmpty ? #"{"title":"","description":"","tags":[]}"# : cards.removeFirst().get()
    }

    func reminder(_: String) async throws -> String { reminder }
}

@MainActor
struct ProcessorTests {
    let data = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    let model = FakeModel()

    func stack(ready: Bool = true, transcript: String = "", picture: String = "") -> Stack {
        let model = model
        return Stack(data: data, services: Services(
            modelReady: { ready },
            model: { _ in model },
            transcribe: { _ in transcript },
            readPicture: { _ in picture },
            remindersChanged: { _, _ in }
        ))
    }

    /// Not through `Stack.add`, which starts the work by itself.
    func put(_ text: String? = nil, _ files: AttachmentKind..., in stack: Stack) async throws -> Item {
        let files = files.map { ["kind": $0.rawValue, "path": "\($0).file"] }
        try stack.core.run("create", ["text": text, "files": files])
        await stack.processor.runAll()
        return try #require(stack.items(in: .stack).first)
    }

    @Test func aNoteGetsItsCardAndReminder() async throws {
        model.cards = [.success(#"{"title":"call Tom","description":"","tags":["tom"]}"#)]
        model.reminder = #"{"when":"tomorrow at 10","again":"","kind":"clock","day":"tomorrow","month":0,"dayOfMonth":0,"hour":10,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}"#
        let item = try await put("Remind me tomorrow at 10 to call Tom", in: stack())
        #expect(item.title == "Call Tom")
        #expect(item.suggestedTags == ["tom"])
        #expect(item.reminder?.start.hasSuffix("T10:00:00") == true)
        #expect(item.jobStatus == "completed")
    }

    @Test func aTranslationIsAskedForAgain() async throws {
        model.cards = [.success(#"{"title":"Купить молоко","description":"","tags":[]}"#), .success(#"{"title":"Buy milk","description":"","tags":[]}"#)]
        let item = try await put("buy milk and some bread", in: stack())
        #expect(item.title == "Buy milk")
        #expect(model.asked.count == 2)
    }

    @Test func aLanguageTheModelDoesNotKnowIsKeptAsItIs() async throws {
        let item = try await put("Напомни завтра купить молоко", in: stack())
        #expect(item.title == "Напомни завтра купить молоко" && item.reminder == nil)
        #expect(item.jobStatus == "completed" && item.missing == nil)
        #expect(model.asked.isEmpty)
    }

    @Test func aNoteWaitsForTheModel() async throws {
        let item = try await put("buy milk", in: stack(ready: false))
        #expect(item.jobStatus == "failed" && item.missing != nil)
        model.cards = [.success(#"{"title":"Buy milk","description":"","tags":[]}"#)]
        let later = stack()
        try later.core.run("requeue", ["error": Processor.modelMissing])
        await later.processor.runAll()
        #expect(later.items(in: .stack).first?.jobStatus == "completed")
    }

    @Test func whatWasHeardIsKeptWithoutTheModel() async throws {
        let transcript = "call Tom about the contract"
        let item = try await put(nil, .audio, in: stack(ready: false, transcript: transcript))
        #expect(item.text == "call Tom about the contract" && item.shownTitle == item.text)
        #expect(item.missing != nil)
        // The card follows when the model is there.
        model.cards = [.success(#"{"title":"Call Tom","description":"","tags":[]}"#)]
        let later = stack(transcript: "not heard again")
        try later.core.run("requeue", ["error": Processor.modelMissing])
        await later.processor.runAll()
        #expect(later.items(in: .stack).first?.title == "Call Tom")
        #expect(later.items(in: .stack).first?.text == "call Tom about the contract")
    }

    @Test func aRewrittenTextLeavesTheOriginalInTheAttachments() async throws {
        model.cards = [.success(#"{"title":"Pay the rent","description":"To the landlord, 900 EUR.","tags":[]}"#)]
        let words = "so I have to pay the rent, the landlord wants 900"
        let item = try await put(words, .image, .image, in: stack(picture: "IBAN"))
        #expect(item.text == "To the landlord, 900 EUR.")
        #expect(item.attachments.map(\.kind) == [.image, .image, .original])
        #expect(item.attachments.map(\.text) == ["IBAN", "IBAN", words])
    }

    @Test func aFailureThatMayPassIsTriedAgainLater() async throws {
        model.cards = [.failure(CoreError(message: "busy"))]
        let stack = stack(picture: "Booking reference QX7L2M")
        let item = try await put(nil, .image, in: stack)
        #expect(item.jobStatus == "pending")
        let wait = try stack.core.ask("next_retry", as: Double.self)
        #expect(try #require(wait) > 5)
    }
}

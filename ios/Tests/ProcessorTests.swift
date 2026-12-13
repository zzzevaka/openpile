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

    func stack(ready: Bool = true, russian: Bool = false, transcript: String = "", picture: String = "") -> Stack {
        let model = model
        return Stack(data: data, services: Services(
            modelReady: { $0 == .apple ? ready : russian },
            model: { _ in model },
            transcribe: { _ in transcript },
            readPicture: { _ in picture },
            remindersChanged: { _, _ in }
        ))
    }

    /// Not through `Stack.add`, which starts the work by itself.
    func put(_ kind: CaptureKind, _ text: String? = nil, in stack: Stack) async throws -> Item {
        try stack.core.run("create", ["kind": kind, "text": text, "file": kind == .text ? nil : "a.file"])
        await stack.processor.runAll()
        return try #require(stack.items.first)
    }

    @Test func aNoteGetsItsCardAndReminder() async throws {
        model.cards = [.success(#"{"title":"call Tom","description":"","tags":["tom"]}"#)]
        model.reminder = #"{"when":"tomorrow at 10","again":"","kind":"clock","day":"tomorrow","month":0,"dayOfMonth":0,"hour":10,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}"#
        let item = try await put(.text, "Remind me tomorrow at 10 to call Tom", in: stack())
        #expect(item.title == "Call Tom")
        #expect(item.suggestedTags == ["tom"])
        #expect(item.reminder?.start.hasSuffix("T10:00:00") == true)
        #expect(item.jobStatus == "completed")
    }

    @Test func aTranslationIsAskedForAgain() async throws {
        model.cards = [.success(#"{"title":"Купить молоко","description":"","tags":[]}"#), .success(#"{"title":"Buy milk","description":"","tags":[]}"#)]
        let item = try await put(.text, "buy milk and some bread", in: stack())
        #expect(item.title == "Buy milk")
        #expect(model.asked.count == 2)
    }

    @Test func russianGetsACardOnceQwenIsThere() async throws {
        let item = try await put(.text, "Напомни завтра купить молоко", in: stack())
        #expect(item.title == "Напомни завтра купить молоко")
        #expect(item.lacksRussianCard && item.missing == nil)
        #expect(model.asked.isEmpty)
        model.cards = [.success(#"{"title":"Купить молоко","description":"","tags":["покупки"]}"#)]
        model.reminder = #"{"a":"завтра","b":"","c":"clock","f":"tomorrow"}"#
        let later = stack(russian: true)
        try later.core.run("redo", ["model": Processor.missing(.qwen)])
        await later.processor.runAll()
        let done = try #require(later.items.first)
        #expect(done.title == "Купить молоко" && !done.lacksRussianCard)
        #expect(done.reminder?.start.hasSuffix("T09:00:00") == true)
    }

    @Test func aNoteWaitsForTheModel() async throws {
        let item = try await put(.text, "buy milk", in: stack(ready: false))
        #expect(item.jobStatus == "failed" && item.missing != nil)
        model.cards = [.success(#"{"title":"Buy milk","description":"","tags":[]}"#)]
        let later = stack()
        try later.core.run("requeue", ["error": Processor.modelMissing])
        await later.processor.runAll()
        #expect(later.items.first?.jobStatus == "completed")
    }

    @Test func whatWasHeardIsKeptWithoutTheModel() async throws {
        let transcript = "call Tom about the contract"
        let item = try await put(.audio, in: stack(ready: false, transcript: transcript))
        #expect(item.transcript == "call Tom about the contract")
        #expect(item.jobStatus == "completed")
        #expect(item.shownTitle == "call Tom about the contract")
        // The card follows when the model is there.
        model.cards = [.success(#"{"title":"Call Tom","description":"","tags":[]}"#)]
        let later = stack(transcript: transcript)
        try later.core.run("redo", ["model": Processor.missing(.apple)])
        await later.processor.runAll()
        #expect(later.items.first?.title == "Call Tom")
    }

    @Test func aFailureThatMayPassIsTriedAgainLater() async throws {
        model.cards = [.failure(CoreError(message: "busy"))]
        let stack = stack(picture: "Booking reference QX7L2M")
        let item = try await put(.screenshot, in: stack)
        #expect(item.jobStatus == "pending")
        let wait = try stack.core.ask("next_retry", as: Double.self)
        #expect(try #require(wait) > 5)
    }
}

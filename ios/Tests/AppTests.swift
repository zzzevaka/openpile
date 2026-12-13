import Foundation
import Testing
import UIKit
@testable import PutOnStack

@MainActor
struct AppTests {
    func folder() throws -> URL {
        let url = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    @Test func sharedCapturesArriveOnceAndInOrder() throws {
        let inbox = try folder()
        try Inbox.put(.text, text: "first", folder: inbox)
        Thread.sleep(forTimeInterval: 0.01)
        try Inbox.put(.screenshot, text: nil, data: Data([1, 2]), fileExtension: "png", folder: inbox)
        // What cannot be stored stays for the next time.
        Inbox.takeAll(folder: inbox) { _, _ in throw CocoaError(.fileWriteOutOfSpace) }
        var taken: [(CaptureKind, Int)] = []
        Inbox.takeAll(folder: inbox) { capture, file in
            taken.append((capture.kind, try file.map { try Data(contentsOf: $0).count } ?? 0))
        }
        #expect(taken.map(\.0) == [.text, .screenshot])
        #expect(taken.map(\.1) == [0, 2])
        Inbox.takeAll(folder: inbox) { _, _ in Issue.record("taken twice") }
    }

    @Test func notesAreEditedTaggedAndDeleted() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { _ in false }, remindersChanged: { _, _ in }))
        try stack.core.run("create", ["kind": CaptureKind.text, "text": "buy milk"])
        stack.reload()
        let item = try #require(stack.items.first)
        stack.set("title", of: item, to: "Milk")
        stack.addTag("Shop", to: item)
        try stack.remind(item, at: .now.addingTimeInterval(3600), repeating: Repeat(every: 2, unit: .day))
        let changed = try #require(stack.items.first)
        #expect(changed.title == "Milk" && changed.tags.map(\.name) == ["Shop"])
        #expect(changed.reminder?.label.hasSuffix("every 2 days") == true)
        #expect(throws: CoreError.self) { try stack.remind(item, at: .now.addingTimeInterval(-3600), repeating: nil) }
        stack.query = "nothing like this"
        #expect(stack.items.isEmpty)
        stack.query = "mil"
        #expect(stack.items.count == 1)
        stack.delete(item)
        #expect(stack.items.isEmpty && stack.error == nil)
    }

    @Test func linksOfTheWidgets() {
        for launch in [Launch.note, .voice, .picture] { #expect(Launch(url: launch.url) == launch) }
        #expect(Launch(url: URL(string: "putonstack://other")!) == nil)
    }

    @Test func shortNotesHaveALanguage() {
        #expect(AppleModel.language(of: "buy milk") == "English")
        #expect(AppleModel.language(of: "Comprar pan y leche") == "Spanish")
        for known in ["buy milk", "Email Tom", "ok", "4471", "Llamar a Carlos", "Call Мария about the contract", "买牛奶"] {
            #expect(AppleModel.unknownLanguage(of: known) == nil, "\(known)")
        }
        #expect(AppleModel.unknownLanguage(of: "проверить логи в Grafana") == "Russian")
        #expect(AppleModel.unknownLanguage(of: "Zadzwonić do mamy jutro rano") == "Polish")
    }

    @Test func textInAPictureIsRead() async throws {
        let size = CGSize(width: 600, height: 200)
        let png = UIGraphicsImageRenderer(size: size).pngData { context in
            UIColor.white.setFill()
            context.fill(CGRect(origin: .zero, size: size))
            ("Booking reference\nQX7L2M" as NSString).draw(at: CGPoint(x: 20, y: 20), withAttributes: [.font: UIFont.systemFont(ofSize: 48)])
        }
        let file = try folder().appending(path: "a.png")
        try png.write(to: file)
        #expect(try await ScreenText.read(file).contains("Booking reference"))
    }
}

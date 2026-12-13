import Foundation
import SwiftUI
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
        try Inbox.put(text: "first", folder: inbox)
        Thread.sleep(forTimeInterval: 0.01)
        try Inbox.put(text: nil, pictures: [(Data([1, 2]), "png"), (Data([3]), "jpg")], folder: inbox)
        // Left by the version before several pictures.
        try Data([4, 5, 6]).write(to: inbox.appending(path: "old.png"))
        try Data(#"{"kind":"screenshot","file":"old.png","at":1}"#.utf8).write(to: inbox.appending(path: "old.json"))
        // What cannot be stored stays for the next time.
        Inbox.takeAll(folder: inbox) { _, _ in throw CocoaError(.fileWriteOutOfSpace) }
        var taken: [(String?, [Int])] = []
        Inbox.takeAll(folder: inbox) { capture, files in
            taken.append((capture.text, try files.map { try Data(contentsOf: $0).count }))
        }
        #expect(taken.map(\.0) == [nil, "first", nil])
        #expect(taken.map(\.1) == [[3], [], [2, 1]])
        Inbox.takeAll(folder: inbox) { _, _ in Issue.record("taken twice") }
    }

    @Test func notesAreEditedTaggedAndDeleted() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        try stack.core.run("create", ["text": "buy milk"])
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

    @Test func attachmentsComeAndGoWithTheirFiles() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, transcribe: { _ in "" }, readPicture: { _ in "" }, remindersChanged: { _, _ in }))
        let recording = try folder().appending(path: "a.wav")
        try Data([1]).write(to: recording)
        stack.addNote("buy milk", pictures: [Data([1])], recordings: [.init(kind: .audio, url: recording, text: "buy milk")])
        stack.addPictures([Data([2]), Data([3])], to: try #require(stack.items.first))
        var item = try #require(stack.items.first)
        #expect(item.attachments.map(\.kind) == [.audio, .image, .image, .image])
        #expect(item.text == "buy milk" && stack.error == nil)
        func count() throws -> Int { try FileManager.default.contentsOfDirectory(atPath: stack.files.path(percentEncoded: false)).count }
        #expect(try count() == 4)
        stack.remove(item.attachments[1])
        item = try #require(stack.items.first)
        #expect(item.attachments.count == 3)
        #expect(try count() == 3)
        stack.delete(item)
        #expect(try count() == 0)
    }

    @Test @available(iOS 27.0, *) func siriRemindersBecomeNotes() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        let calendar = Calendar.current
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 13, hour: 10)))
        func start(_ due: DateComponents) throws -> String { Stack.local.string(from: try CreateReminderIntent.start(due, now: now)) }
        #expect(try start(DateComponents(year: 2026, month: 12, day: 14)) == "2026-12-14T09:00:00")
        #expect(try start(DateComponents(year: 2026, month: 12, day: 13)) == "2026-12-13T11:00:00")
        #expect(try start(DateComponents(year: 2026, month: 12, day: 14, hour: 17, minute: 30)) == "2026-12-14T17:30:00")

        let weekly = try Repeat(Calendar.RecurrenceRule(calendar: calendar, frequency: .weekly, interval: 2))
        #expect(weekly == Repeat(every: 2, unit: .week))
        #expect(throws: CoreError.self) { try Repeat(Calendar.RecurrenceRule(calendar: calendar, frequency: .yearly)) }

        let id = try stack.add(text: "Call Mark", files: [], tags: ["work"], remindAt: .now.addingTimeInterval(7200), repeating: weekly)
        let item = try #require(stack.items.first { $0.id == id })
        #expect(item.text == "Call Mark" && item.tags.map(\.name) == ["work"] && item.reminder?.repeat == weekly)
        #expect(ReminderEntity(item).title == "Call Mark")
    }

    @Test @available(iOS 27.0, *) func siriCreatesAReminder() async throws {
        let intent = CreateReminderIntent()
        intent.title = "Call Mark"
        intent.note = "about the rent"
        let tomorrow = try #require(Calendar.current.date(byAdding: .day, value: 1, to: .now))
        intent.dueDate = Calendar.current.dateComponents([.year, .month, .day], from: tomorrow)
        let made = try #require(try await intent.perform().value)
        let item = try #require(Stack.shared.item(made.id))
        defer { Stack.shared.delete(item) }
        #expect(item.text == "Call Mark\n\nabout the rent")
        #expect(item.reminder?.start.hasSuffix("T09:00:00") == true)
        #expect(try await ReminderQuery().entities(for: [made.id]).count == 1)

        intent.dueDate = Calendar.current.dateComponents([.year, .month, .day, .hour], from: .now.addingTimeInterval(-7200))
        await #expect(throws: (any Error).self) { try await intent.perform() }
    }

    @Test func everyPictureHasAPlaceInTheAlbum() {
        #expect(Album<EmptyView>.rows(5) == [0..<2, 2..<5])
        for n in 1...20 {
            let rows = Album<EmptyView>.rows(n)
            #expect(rows.flatMap(Array.init) == Array(0..<n) && rows.allSatisfy { 1...3 ~= $0.count }, "\(n)")
        }
    }

    @Test func aNoteGoesToTheArchiveAndBack() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        stack.addNote("buy milk")
        stack.setArchived(try #require(stack.items.first), true)
        #expect(stack.items.isEmpty && stack.archive.first?.archived == true)
        stack.archiveQuery = "bread"
        #expect(stack.archive.isEmpty)
        stack.archiveQuery = ""
        stack.setArchived(try #require(stack.archive.first), false)
        #expect(stack.archive.isEmpty && stack.items.count == 1 && stack.error == nil)
    }

    @Test func shortNotesHaveALanguage() {
        #expect(AppleModel.language(of: "buy milk") == "English")
        #expect(AppleModel.language(of: "Comprar pan y leche") == "Spanish")
        for known in ["buy milk", "Email Tom", "ok", "4471", "Llamar a Carlos", "Call Мария about the contract", "买牛奶"] {
            #expect(AppleModel.knowsLanguage(of: known), "\(known)")
        }
        for unknown in ["купить молоко", "проверить логи в Grafana", "Zadzwonić do mamy jutro rano"] {
            #expect(!AppleModel.knowsLanguage(of: unknown), "\(unknown)")
        }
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

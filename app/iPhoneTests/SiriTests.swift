import Foundation
import Testing
@testable import PutOnStack

@MainActor
struct SiriTests {
    @Test @available(iOS 27.0, *) func siriRemindersBecomeNotes() throws {
        let stack = Stack(data: URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        let calendar = Calendar.current
        let now = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 13, hour: 10)))
        func start(_ due: DateComponents) throws -> String { LocalTime(try CreateReminderIntent.start(due, now: now), in: .current).text }
        #expect(try start(DateComponents(year: 2026, month: 12, day: 14)) == "2026-12-14T09:00:00")
        #expect(try start(DateComponents(year: 2026, month: 12, day: 13)) == "2026-12-13T11:00:00")
        #expect(try start(DateComponents(year: 2026, month: 12, day: 14, hour: 17, minute: 30)) == "2026-12-14T17:30:00")

        let weekly = try Repeat(Calendar.RecurrenceRule(calendar: calendar, frequency: .weekly, interval: 2))
        #expect(weekly == Repeat(every: 2, unit: .week))
        #expect(try Repeat(Calendar.RecurrenceRule(calendar: calendar, frequency: .yearly)) == Repeat(every: 1, unit: .year))
        #expect(throws: CoreError.self) { try Repeat(Calendar.RecurrenceRule(calendar: calendar, frequency: .weekly, weekdays: [.every(.monday), .every(.friday)])) }

        let id = try stack.add(text: "Call Mark", files: [], tags: ["work"], remindAt: .now.addingTimeInterval(7200), repeating: weekly)
        let item = try #require(stack.items(in: .stack).first { $0.id == id })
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
}

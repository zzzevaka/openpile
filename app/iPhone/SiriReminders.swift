import AppIntents
import CoreLocation
import GeoToolbox

// Apple's schema for reminders. With it Siri can give "Remind me to call Mark tomorrow" to this app, also
// when the app is not named. The schema wants all of these types, also those that the app has no use for.

@available(iOS 27.0, *)
@AppIntent(schema: .reminders.createReminder)
struct CreateReminderIntent {
    static let supportedModes: IntentModes = .background

    var title: String
    var list: ListEntity?
    var note: AttributedString?
    var isFlagged: Bool?
    @Parameter(title: "Images", default: [], supportedContentTypes: [.image]) var images: [IntentFile]
    @Parameter(title: "Tags", default: []) var tags: Set<String>
    @Parameter(title: "URLs", default: []) var urls: [URL]
    var dueDate: DateComponents?
    var recurrence: Calendar.RecurrenceRule?
    var locationTrigger: LocationTriggerEntity?
    var section: SectionEntity?

    @MainActor func perform() async throws -> some ReturnsValue<ReminderEntity> {
        // Refused, not left out: the user would wait for a reminder that never comes.
        if locationTrigger != nil { throw CoreError(message: "OpenPile cannot remind at a place") }
        let repeating = try recurrence.map(Repeat.init)
        if repeating != nil, dueDate == nil { throw $dueDate.needsValueError("When should it start?") }
        let start = try dueDate.map { try Self.start($0, now: .now) }
        if let start, repeating == nil, start <= .now { throw CoreError(message: "This time has passed") }
        let text = [title, note.map { String($0.characters) } ?? "", urls.map(\.absoluteString).joined(separator: "\n")]
            .filter { !$0.isEmpty }.joined(separator: "\n\n")
        let files = images.compactMap { Pictures.file(of: $0.data) }
        let stack = Stack.shared
        let id = try stack.add(text: text, files: files, tags: tags.sorted(), remindAt: start, repeating: repeating)
        guard let item = stack.item(id) else { throw CoreError(message: "not found") }
        return .result(value: ReminderEntity(item))
    }

    /// A day without a time is its morning, as in a note; today, if that has passed, an hour from now.
    static func start(_ due: DateComponents, now: Date) throws -> Date {
        var due = due
        let calendar = due.calendar ?? .current
        let timed = due.hour != nil
        if !timed { (due.hour, due.minute) = (9, 0) }
        guard let date = calendar.date(from: due) else { throw CoreError(message: "Unknown time") }
        return !timed && date <= now && calendar.isDate(date, inSameDayAs: now) ? now.addingTimeInterval(3600) : date
    }
}

extension Repeat {
    @available(iOS 18.0, *)
    init(_ rule: Calendar.RecurrenceRule) throws {
        let units: [Calendar.RecurrenceRule.Frequency: Unit] = [.minutely: .minute, .hourly: .hour, .daily: .day, .weekly: .week, .monthly: .month, .yearly: .year]
        // One weekday, day of the month or month is that of the start.
        guard let unit = units[rule.frequency], rule.end == .never, rule.weekdays.count < 2, rule.daysOfTheMonth.count < 2,
              rule.months.count < 2, rule.hours.count < 2, rule.minutes.count < 2
        else { throw CoreError(message: "OpenPile can only repeat every few minutes, hours, days, weeks, months or years") }
        self.init(every: rule.interval, unit: unit)
    }
}

@available(iOS 27.0, *)
@AppEntity(schema: .reminders.reminder)
struct ReminderEntity {
    static let defaultQuery = ReminderQuery()
    let id: String
    var title: String
    var note: AttributedString?
    var tags: Set<String>
    var urls: [URL]
    var dueDate: DateComponents?
    var recurrence: Calendar.RecurrenceRule?
    var isCompleted: Bool
    var isFlagged: Bool?
    var creationDate: Date?
    var completionDate: Date?
    var list: ListEntity
    var locationTrigger: LocationTriggerEntity?

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(title)") }

    init(_ item: Item) {
        id = item.id
        title = item.shownTitle
        note = item.preview.isEmpty ? nil : AttributedString(item.preview)
        tags = Set(item.tags.map(\.name))
        urls = []
        dueDate = item.reminder?.nextAt.map { Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: $0) }
        isCompleted = false
        creationDate = item.createdAt
        list = .stack
    }
}

@available(iOS 27.0, *)
struct ReminderQuery: EntityStringQuery {
    @MainActor func entities(for identifiers: [String]) async throws -> [ReminderEntity] {
        // Not those of locked folders, which Siri would read out.
        identifiers.compactMap(Stack.shared.item).filter { !Stack.shared.isLocked($0.place) }.map(ReminderEntity.init)
    }

    @MainActor func entities(matching string: String) async throws -> [ReminderEntity] {
        // Only the stack, never a locked folder.
        return Stack.shared.find(string).filter { $0.reminder != nil }.map(ReminderEntity.init)
    }
}

/// There is one list, the stack.
@available(iOS 27.0, *)
@AppEntity(schema: .reminders.list)
struct ListEntity {
    static let defaultQuery = ListQuery()
    static let stack = ListEntity()
    let id: String
    var name: String
    var type: ListType

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }

    private init() {
        id = "stack"
        name = "Stack"
        type = .standard
    }
}

@available(iOS 27.0, *)
@AppEnum(schema: .reminders.listType)
enum ListType: String {
    case standard
    static let caseDisplayRepresentations: [Self: DisplayRepresentation] = [.standard: "Standard"]
}

@available(iOS 27.0, *)
struct ListQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [ListEntity] { identifiers.contains("stack") ? [.stack] : [] }
    func entities(matching string: String) async throws -> [ListEntity] { string.localizedCaseInsensitiveContains("stack") ? [.stack] : [] }
    func suggestedEntities() async throws -> [ListEntity] { [.stack] }
}

// Not in the app: their queries find nothing.

@available(iOS 27.0, *)
@AppEntity(schema: .reminders.section)
struct SectionEntity {
    static let defaultQuery = SectionQuery()
    let id: String
    var name: String
    var list: ListEntity
    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }
}

@available(iOS 27.0, *)
struct SectionQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [SectionEntity] { [] }
    func entities(matching string: String) async throws -> [SectionEntity] { [] }
}

@available(iOS 27.0, *)
@AppEntity(schema: .reminders.locationTrigger)
struct LocationTriggerEntity {
    static let defaultQuery = LocationTriggerQuery()
    let id: String
    var place: GeoToolbox.PlaceDescriptor
    var event: LocationTriggerEvent
    var displayRepresentation: DisplayRepresentation { "Place" }
}

@available(iOS 27.0, *)
struct LocationTriggerQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [LocationTriggerEntity] { [] }
    func entities(matching string: String) async throws -> [LocationTriggerEntity] { [] }
}

@available(iOS 27.0, *)
@AppEnum(schema: .reminders.locationTriggerEvent)
enum LocationTriggerEvent: String {
    case arrive, depart
    static let caseDisplayRepresentations: [Self: DisplayRepresentation] = [.arrive: "Arrive", .depart: "Depart"]
}

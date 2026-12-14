import Foundation

struct Repeat: Codable, Hashable {
    enum Unit: String, Codable, CaseIterable { case minute, hour, day, week, month, year }
    var every: Int
    var unit: Unit

    static let range = 1...999
}

/// A time on the clock, without a time zone: "daily at 9:00" means 9:00 wherever the user is.
struct LocalTime: Hashable, Comparable {
    /// As if it were in UTC.
    private var date: Date

    private static let utc: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return calendar
    }()

    private static let parts: Set<Calendar.Component> = [.year, .month, .day, .hour, .minute, .second]

    init?(year: Int, month: Int, day: Int, hour: Int = 0, minute: Int = 0, second: Int = 0) {
        let given = DateComponents(year: year, month: month, day: day, hour: hour, minute: minute, second: second)
        // A 30 February would become a day of March.
        guard let date = Self.utc.date(from: given), Self.utc.dateComponents(Self.parts, from: date) == given else { return nil }
        self.date = date
    }

    /// "2026-12-13T09:00", optionally with seconds.
    init?(_ text: String) {
        let halves = text.split(separator: "T", omittingEmptySubsequences: false)
        guard halves.count == 2 else { return nil }
        let day = halves[0].split(separator: "-").map { Int($0) }, time = halves[1].split(separator: ":").map { Int($0) }
        guard day.count == 3, 2...3 ~= time.count, let y = day[0], let mo = day[1], let d = day[2], let h = time[0], let mi = time[1] else { return nil }
        guard let s = time.count == 3 ? time[2] : 0 else { return nil }
        self.init(year: y, month: mo, day: d, hour: h, minute: mi, second: s)
    }

    init(_ moment: Date, in zone: TimeZone) {
        var calendar = Self.utc
        calendar.timeZone = zone
        date = Self.utc.date(from: calendar.dateComponents(Self.parts, from: moment))!
    }

    var text: String {
        let p = Self.utc.dateComponents(Self.parts, from: date)
        return String(format: "%04d-%02d-%02dT%02d:%02d:%02d", p.year!, p.month!, p.day!, p.hour!, p.minute!, p.second!)
    }

    func moment(in zone: TimeZone) -> Date {
        var calendar = Self.utc
        calendar.timeZone = zone
        return calendar.date(from: Self.utc.dateComponents(Self.parts, from: date))!
    }

    /// Days, weeks, months and years; the clock time stays.
    func adding(_ n: Int, _ unit: Repeat.Unit) -> LocalTime {
        let component: Calendar.Component = switch unit {
        case .minute: .minute
        case .hour: .hour
        case .day: .day
        case .week: .weekOfYear
        case .month: .month
        case .year: .year
        }
        var later = self
        later.date = Self.utc.date(byAdding: component, value: n, to: date)!
        return later
    }

    func at(hour: Int, minute: Int) -> LocalTime {
        var other = self
        other.date = Self.utc.startOfDay(for: date).addingTimeInterval(Double(hour * 60 + minute) * 60)
        return other
    }

    var year: Int { Self.utc.component(.year, from: date) }
    /// 0 is Monday.
    var weekday: Int { (Self.utc.component(.weekday, from: date) + 5) % 7 }

    static func < (a: Self, b: Self) -> Bool { a.date < b.date }
}

struct Reminder: Hashable {
    /// A `LocalTime` as text.
    let start: String
    let `repeat`: Repeat?
    /// Nil: one for a single time, which has passed.
    let nextAt: Date?

    /// Nil if the start is no time or the interval is out of range.
    init?(_ start: String, _ repeating: Repeat?, now: Date = .now) {
        guard let time = LocalTime(start), repeating.map({ Repeat.range ~= $0.every }) ?? true else { return nil }
        (self.start, self.repeat) = (start, repeating)
        nextAt = Self.occurrences(time, repeating, after: now, count: 1, in: .current).first
    }

    func occurrences(after: Date, count: Int) -> [Date] {
        LocalTime(start).map { Self.occurrences($0, `repeat`, after: after, count: count, in: .current) } ?? []
    }

    /// Each is worked out from the start, so "monthly on the 31st" goes 31 January, 28 February, 31 March.
    static func occurrences(_ start: LocalTime, _ repeating: Repeat?, after: Date, count: Int, in zone: TimeZone) -> [Date] {
        let first = start.moment(in: zone)
        guard let repeating else { return first > after ? [first] : [] }
        func nth(_ k: Int) -> Date {
            let n = k * repeating.every
            // Minutes and hours pass in real time; the others keep the clock time.
            return switch repeating.unit {
            case .minute: first.addingTimeInterval(Double(n) * 60)
            case .hour: first.addingTimeInterval(Double(n) * 3600)
            default: start.adding(n, repeating.unit).moment(in: zone)
            }
        }
        // At least as long as the real unit, so the estimate never overshoots; one step back for clock changes.
        let hour = 3600.0
        let longest: Double = switch repeating.unit {
        case .minute: 60
        case .hour: hour
        case .day: 25 * hour
        case .week: (7 * 24 + 1) * hour
        case .month: (31 * 24 + 1) * hour
        case .year: (366 * 24 + 1) * hour
        }
        var k = max(0, Int(after.timeIntervalSince(first) / (longest * Double(repeating.every))) - 1)
        var found: [Date] = []
        while found.count < count {
            let at = nth(k)
            if at > after { found.append(at) }
            k += 1
        }
        return found
    }
}

/// A notification to hand over to the system.
struct Planned: Equatable {
    var at: Date
    var title: String
    var body: String

    /// By an id of the note and the time. The system keeps 64, also while the app is not opened for days: first
    /// the next one of every note, so that a frequent one does not crowd out the others, then the earliest.
    static func all(for items: [Item], now: Date = .now) -> [String: Planned] {
        let times = items.flatMap { item in (item.reminder?.occurrences(after: now, count: 60) ?? []).enumerated().map { ($0 > 0 ? 1 : 0, item, $1) } }
        let next = times.sorted { ($0.0, $0.2) < ($1.0, $1.2) }.prefix(60).map { _, item, at in
            ("\(item.id):\(Int(at.timeIntervalSince1970))",
             Planned(at: at, title: item.title.isEmpty ? "OpenPile" : item.title, body: String(item.preview.prefix(200))))
        }
        return Dictionary(next) { first, _ in first }
    }
}

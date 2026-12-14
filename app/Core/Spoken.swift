import Foundation

/// A reminder asked for in words, as the model reports it. The model only repeats what was said:
/// what it quotes is checked here, and the arithmetic is done here.
struct Spoken: Equatable {
    enum When: String, Decodable {
        case none, delay, clock
        /// `amount` and `unit` before the event at `day` and `time`.
        case before
    }

    /// The words that say when; without them there is no request.
    var words = ""
    var repeatWords = ""
    var when = When.none
    var amount = 0
    var unit: Repeat.Unit?
    /// "today", "tomorrow", "aftertomorrow", "fri", "12-25" or empty.
    var day = ""
    /// "09:00" or empty.
    var time = ""
    var every = 0
    var repeatUnit: Repeat.Unit?

    /// The answer of the model, see `Prompts.reminder`.
    struct Answer: Decodable {
        var when: String
        var again: String
        var kind: When
        var day: String
        var month: Int
        var dayOfMonth: Int
        /// -1: not said.
        var hour: Int
        var minute: Int
        var amount: Int
        var unit: String
        var every: Int
        var everyUnit: String
    }

    /// Repairs what small models get wrong although the words are there: they quote well, but
    /// often misread what they have quoted. `note`: all that was written or said.
    init(_ answer: Answer, in note: String) {
        var answer = answer
        if SpokenWords.saysAgain(note), let (every, unit) = SpokenWords.interval(note) {
            (answer.every, answer.everyUnit, answer.again) = (every, unit.rawValue, note)
        }
        let again = SpokenWords.saysAgain(note) && !answer.again.isEmpty
        words = answer.when
        (amount, unit) = (answer.amount, Repeat.Unit(rawValue: answer.unit))
        // It sees no request in "remind me every day to stretch".
        when = again && answer.kind == .none ? .clock : answer.kind
        if again { (repeatWords, every, repeatUnit) = (answer.again, answer.every, Repeat.Unit(rawValue: answer.everyUnit)) }
        day = switch answer.day {
        case "none": ""
        case "date": String(format: "%02d-%02d", answer.month, answer.dayOfMonth)
        case "today", "tomorrow", "aftertomorrow": answer.day
        default: String(answer.day.prefix(3))
        }
        if 0..<24 ~= answer.hour { time = String(format: "%02d:%02d", answer.hour, min(max(answer.minute, 0), 59)) }
        check(note)
    }

    init(words: String = "", repeatWords: String = "", when: When = .none, amount: Int = 0, unit: Repeat.Unit? = nil,
         day: String = "", time: String = "", every: Int = 0, repeatUnit: Repeat.Unit? = nil) {
        (self.words, self.repeatWords, self.when, self.amount, self.unit) = (words, repeatWords, when, amount, unit)
        (self.day, self.time, self.every, self.repeatUnit) = (day, time, every, repeatUnit)
    }

    mutating func check(_ text: String) {
        let note = text.lowercased()
        if when != .none, !words.isEmpty, !note.contains(words.lowercased()) { words = text } // invented, or taken from the examples of the prompt
        let said = words.lowercased()
        checkRepeat(text)
        let before = ["before", "antes", "за "].contains { note.contains($0) }
        if when == .delay, ["before", "antes"].contains(where: { said.contains($0) }) {
            when = .before
        } else if when == .before, !before {
            when = .clock
        }
        if when == .delay || when == .before, let (n, u) = SpokenWords.length(said) { (amount, unit) = (n, u) }
        // "Birthday on 04.10. Remind me every year at 10": what comes back every year has its day elsewhere in the note.
        let yearly = repeatUnit == .year ? SpokenWords.date(note) : nil
        if yearly != nil, when == .delay, SpokenWords.length(said) == nil { when = .clock }
        // "Tomorrow every two hours" reported as a delay of two hours.
        if when == .delay || when == .clock, SpokenWords.saysTomorrow(said) { (when, day) = (.clock, "tomorrow") }
        // The day and hour of an event are elsewhere in the note, those of the reminder itself in its words.
        let place = when == .before ? note : said
        if when != .delay { day = SpokenWords.day(place) ?? yearly ?? day }
        // A day and month in figures that the model has turned round.
        if day.first?.isNumber == true, let date = SpokenWords.date(note), date.split(separator: "-").reversed().joined(separator: "-") == day { day = date }
        if let named = SpokenWords.hour(place) {
            time = named
        } else if !SpokenWords.namesHour(note) {
            time = (when == .clock ? SpokenWords.partOfDay(said) : nil) ?? ""
        }
        if when != .delay { time = SpokenWords.halfOfDay(said, time) ?? time }
    }

    private mutating func checkRepeat(_ text: String) {
        if !SpokenWords.saysAgain(text) {
            // Small models like to repeat what was asked for once. A reminder too few is the smaller harm.
            (repeatWords, repeatUnit) = ("", nil)
        }
        if when == .none { return }
        if repeatWords.isBlank, repeatUnit != nil { repeatWords = "every" } // not quoted, but said
        if let (n, u) = SpokenWords.interval(repeatWords) {
            (every, repeatUnit) = (n, u)
        } else if !repeatWords.isBlank, repeatUnit == nil, when == .delay {
            // In words that `interval` does not know. Only a delay tells the interval as well;
            // anything else would be a guess, so it is reminded of once.
            (every, repeatUnit) = (amount, unit)
        }
    }

    /// Start and repeat, counted from the moment when it was said. Nil if there is no request or
    /// it makes no sense.
    func resolve(said moment: Date, in zone: TimeZone) -> (LocalTime, Repeat?)? {
        // "Every two hours" can be quoted as either.
        if words.isBlank, repeatWords.isBlank { return nil }
        let now = LocalTime(moment, in: zone)
        // "today" says no more than an hour alone; a model writes 00:00 for no hour.
        let time = Self.clockTime(time).flatMap { $0 == (0, 0) ? nil : $0 }
        let again = repeatWords.isBlank ? nil : repeatUnit
        let every = min(max(every, Repeat.range.lowerBound), Repeat.range.upperBound)
        let start: LocalTime?
        switch when {
        case .none: return nil
        case .delay: start = delayed(moment, in: zone, time)
        case .before:
            guard let event = clock(now, time), let unit, 1...1000 ~= amount else { return nil }
            start = event.adding(-amount, unit)
        case .clock:
            // "Every day" with no hour: at the usual morning hour; "every 3 hours": from now.
            start = clock(now, time) ?? again.flatMap { unit in
                switch unit {
                case .minute: LocalTime(moment.addingTimeInterval(Double(every) * 60), in: zone)
                case .hour: LocalTime(moment.addingTimeInterval(Double(every) * 3600), in: zone)
                default: clock(now, Self.morning)
                }
            }
        }
        guard let start else { return nil }
        // "Every 14 days" is how a model may put "every two weeks".
        if again == .day, every % 7 == 0 { return (start, Repeat(every: every / 7, unit: .week)) }
        return (start, again.map { Repeat(every: every, unit: $0) })
    }

    /// For "tomorrow" and the like.
    private static let morning = (hour: 9, minute: 0)

    private static func clockTime(_ text: String) -> (hour: Int, minute: Int)? {
        let parts = text.split(separator: ":").map { Int($0) }
        guard parts.count == 2, let h = parts[0], let m = parts[1], 0..<24 ~= h, 0..<60 ~= m else { return nil }
        return (h, m)
    }

    private func clock(_ now: LocalTime, _ time: (hour: Int, minute: Int)?) -> LocalTime? {
        if let date = date(now) {
            let time = time ?? Self.morning
            let at = date.at(hour: time.hour, minute: time.minute)
            // "On Saturday at 9", said on Saturday at noon, is a week later.
            return at <= now && SpokenWords.weekdays.contains(day) ? at.adding(1, .week) : at
        }
        // Only a time: the next one on the clock.
        guard let time else { return nil }
        let today = now.at(hour: time.hour, minute: time.minute)
        return today > now ? today : today.adding(1, .day)
    }

    /// The next such day; a weekday that is today means today, like "today" itself.
    private func date(_ now: LocalTime) -> LocalTime? {
        let today = now.at(hour: 0, minute: 0)
        switch day {
        case "", "today": return nil
        case "tomorrow": return today.adding(1, .day)
        case "aftertomorrow": return today.adding(2, .day)
        default:
            if let weekday = SpokenWords.weekdays.firstIndex(of: day) { return today.adding((weekday - now.weekday + 7) % 7, .day) }
            // Month and day, also the other way round as people write it ("20-12").
            let parts = day.split { "-./".contains($0) }.compactMap { Int($0) }
            guard parts.count == 2, let date = LocalTime(year: now.year, month: parts[0], day: parts[1]) ?? LocalTime(year: now.year, month: parts[1], day: parts[0])
            else { return nil }
            return date >= today ? date : date.adding(1, .year)
        }
    }

    private func delayed(_ moment: Date, in zone: TimeZone, _ time: (hour: Int, minute: Int)?) -> LocalTime? {
        // A longer delay is a misunderstanding, not a plan.
        guard let unit, 1...1000 ~= amount else { return nil }
        switch unit { // real time, also over a clock change
        case .minute: return LocalTime(moment.addingTimeInterval(Double(amount) * 60), in: zone)
        case .hour: return LocalTime(moment.addingTimeInterval(Double(amount) * 3600), in: zone)
        default: break
        }
        let day = LocalTime(moment, in: zone).adding(amount, unit)
        return time.map { day.at(hour: $0.hour, minute: $0.minute) } ?? day
    }
}

private extension String {
    var isBlank: Bool { allSatisfy(\.isWhitespace) }
}

/// What the words of a note say about time, in English, Spanish and Russian. The text is in lower case.
enum SpokenWords {
    static let weekdays = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]

    /// Whether a note asks for anything more than once.
    static func saysAgain(_ text: String) -> Bool {
        let again = [
            "кажд", "раз в ", "ежечасн", "ежедневн", "еженедельн", "ежемесячн", "ежегодн", "по утрам", "по вечерам", "по будням", "по выходным",
            "по понедельникам", "по вторникам", "по средам", "по четвергам", "по пятницам", "по субботам", "по воскресеньям",
            "every ", "each ", "hourly", "daily", "weekly", "monthly", "yearly", "annually",
            "cada ", "todos los", "todas las", "diariamente", "semanalmente", "mensualmente", "anualmente",
        ]
        let text = text.lowercased()
        return again.contains { text.contains($0) }
    }

    /// "At 4 pm", "at 16:30", "a las 9" as "16:00", "16:30", "09:00", if the text names one hour only.
    static func hour(_ text: String) -> String? {
        let text = text.lowercased().replacing("a las ", with: "at ").replacing("a la ", with: "at ")
        let words = text.split { $0.isWhitespace || $0 == "," }.map(String.init)
        let hours = words.indices.dropLast().filter { words[$0] == "at" }.compactMap { i -> String? in
            var said = words[i + 1][...]
            while let last = said.last, ".!?".contains(last) { said.removeLast() }
            let digits = said.hasSuffix("am") || said.hasSuffix("pm") ? said.dropLast(2) : said
            let parts = digits.split(separator: ":", omittingEmptySubsequences: false).map { Int($0) }
            guard 1...2 ~= parts.count, let hour = parts[0], let minute = parts.count == 2 ? parts[1] : 0 else { return nil }
            let next = i + 2 < words.count ? words[i + 2] : ""
            let pm = said.hasSuffix("pm") || next.hasPrefix("pm") || next.hasPrefix("p.m")
            let full = pm && hour < 12 ? hour + 12 : hour
            return 0..<24 ~= full && 0..<60 ~= minute ? String(format: "%02d:%02d", full, minute) : nil
        }
        return hours.count == 1 ? hours[0] : nil
    }

    /// Whether the note names an hour at all, in digits or words.
    static func namesHour(_ note: String) -> Bool {
        note.contains { $0.isASCII && $0.isNumber } || note.contains("в час") || Words.split(note).contains { number($0) != nil }
    }

    /// The length of time in "через полтора часа", "two hours before" or "напомни через 20 минут".
    static func length(_ words: String) -> (Int, Repeat.Unit)? {
        let after = ["через ", "in ", "en ", "dentro de ", "за "].compactMap { word -> Substring? in
            guard let at = words.range(of: word, options: .backwards) else { return nil }
            let startsWord = at.lowerBound == words.startIndex || !words[words.index(before: at.lowerBound)].isWordPart
            return startsWord ? words[at.upperBound...] : nil
        }
        return ([words[...]] + after).lazy.compactMap { interval("every \($0)") }.first
    }

    /// The one day that the words name: a weekday, the day after tomorrow, or a day of a month.
    static func day(_ words: String) -> String? {
        let days = [
            ["monday", "lunes", "понедельник"], ["tuesday", "martes", "вторник"], ["wednesday", "miércoles", "сред"], ["thursday", "jueves", "четверг"],
            ["friday", "viernes", "пятниц"], ["saturday", "sábado", "суббот"], ["sunday", "domingo", "воскресень"],
        ]
        if ["послезавтра", "day after tomorrow", "pasado mañana"].contains(where: { words.contains($0) }) { return "aftertomorrow" }
        if let date = date(words) { return date }
        let rest = Words.split(words).filter { !$0.hasPrefix("средн") && !$0.hasPrefix("средс") } // not a Wednesday
        let named = days.indices.filter { i in rest.contains { word in days[i].contains { word.hasPrefix($0) } } }
        return named.count == 1 ? weekdays[named[0]] : nil
    }

    /// "04.10" as the model writes it, "10-04". With a point the day comes first, with a slash as in the user's region.
    /// Nil for what looks like an hour, a number or a price, and if there are several.
    private static func figures(_ words: String, dayFirst: Bool) -> String? {
        let dates = words.matches(of: #/(?:^|[^\d.,/$€£:-])(\d{1,2})([./])(\d{1,2})(?:[./](?:\d{4}|\d{2}))?(?![\d/:%]|[.,]\d|\s*(?:am|pm|a\.m|p\.m|[$€£₽]|eur|usd|руб))/#).compactMap { match -> String? in
            let before = words[..<match.1.startIndex].split(whereSeparator: \.isWhitespace).last
            let point = match.2 == "."
            // "At 9.05", and "1.5 hours".
            if point, match.3.count == 1 || before.map({ ["at", "в", "las", "la", "к", "до", "после"].contains($0) }) == true { return nil }
            guard let a = Int(match.1), let b = Int(match.3), !(a == 24 && b == 7 && !point) else { return nil } // not "24/7"
            func date(_ day: Int, _ month: Int) -> String? { LocalTime(year: 2024, month: month, day: day).map { _ in String(format: "%02d-%02d", month, day) } }
            return point || dayFirst ? date(a, b) ?? date(b, a) : date(b, a) ?? date(a, b)
        }
        return Set(dates).count == 1 ? dates[0] : nil
    }

    /// Whether 4/10 is in October where the user lives.
    static let dayFirst: Bool = {
        let order = DateFormatter.dateFormat(fromTemplate: "Md", options: 0, locale: .current) ?? "d/M"
        return (order.firstIndex(of: "d") ?? order.startIndex) < (order.firstIndex(of: "M") ?? order.endIndex)
    }()

    /// A day of a month, in words or figures.
    static func date(_ words: String, dayFirst: Bool = dayFirst) -> String? {
        let months = [
            ["january", "enero", "январ"], ["february", "febrero", "феврал"], ["march", "marzo", "март"], ["april", "abril", "апрел"],
            ["may", "mayo", "мая"], ["june", "junio", "июн"], ["july", "julio", "июл"], ["august", "agosto", "август"],
            ["september", "septiembre", "сентябр"], ["october", "octubre", "октябр"], ["november", "noviembre", "ноябр"], ["december", "diciembre", "декабр"],
        ]
        let said = Words.split(words)
        for (i, word) in said.enumerated() {
            // A word of its own in English and Spanish ("may", "march"), a stem in Russian.
            let month = months.firstIndex { $0.contains { name in name.allSatisfy(\.isASCII) ? word == name : word.hasPrefix(name) } }
            guard let month else { continue }
            // "25 December", "25 de diciembre", "December 25".
            let day = [i - 1, i - 2, i + 1].filter(said.indices.contains).compactMap { at -> Int? in
                var digits = said[at][...]
                while digits.last?.isLetter == true { digits.removeLast() }
                return Int(digits)
            }.first { 1...31 ~= $0 }
            if let day { return String(format: "%02d-%02d", month + 1, day) }
        }
        return figures(words, dayFirst: dayFirst)
    }

    static func partOfDay(_ words: String) -> String? {
        let parts = [
            ("evening", "19:00"), ("tonight", "19:00"), ("noche", "19:00"), ("вечер", "19:00"),
            ("afternoon", "14:00"), ("tarde", "14:00"), ("noon", "12:00"), ("mediodía", "12:00"), ("полдень", "12:00"),
            ("morning", "09:00"), ("la mañana", "09:00"), ("утр", "09:00"),
        ]
        return parts.first { words.contains($0.0) }?.1
    }

    static func saysTomorrow(_ words: String) -> Bool {
        let said = Words.split(words)
        return said.enumerated().contains { i, word in
            let before = i > 0 ? said[i - 1] : ""
            return switch word {
            case "завтра": true
            case "tomorrow": before != "after"
            // "Por la mañana" is the morning, "pasado mañana" the day after tomorrow.
            case "mañana": before != "la" && before != "pasado"
            default: false
            }
        }
    }

    private static let numbers: [String: Int] = {
        let words: [(Int, [String])] = [
            (2, ["два", "две", "второй", "вторую", "второе", "two", "other", "second", "dos"]), (3, ["три", "третий", "третью", "three", "third", "tres"]),
            (4, ["четыре", "four", "cuatro"]), (5, ["пять", "five", "cinco"]), (6, ["шесть", "six", "seis"]), (7, ["семь", "seven", "siete"]),
            (8, ["восемь", "eight", "ocho"]), (9, ["девять", "nine", "nueve"]), (10, ["десять", "ten", "diez"]), (11, ["одиннадцать", "eleven", "once"]),
            (12, ["двенадцать", "twelve", "doce"]), (15, ["пятнадцать", "fifteen", "quince"]), (20, ["двадцать", "twenty", "veinte"]), (25, ["veinticinco"]),
            (30, ["тридцать", "thirty", "treinta"]), (40, ["сорок", "forty", "cuarenta"]), (50, ["пятьдесят", "fifty", "cincuenta"]),
        ]
        return Dictionary(uniqueKeysWithValues: words.flatMap { n, names in names.map { ($0, n) } })
    }()

    /// Digits or a word.
    private static func number(_ word: String) -> Int? { Int(word) ?? numbers[word] }

    /// The unit that a word stands for; "every morning" is every day, "every Friday" every week.
    private static func unit(_ word: String) -> Repeat.Unit? {
        let stems: [(Repeat.Unit, [String])] = [
            (.minute, ["минут", "minut"]),
            (.hour, ["час", "hour", "hora"]),
            (.day, ["день", "дня", "дней", "day", "día", "утр", "вечер", "morning", "evening", "mañana", "tarde", "noche"]),
            (.week, [
                "недел", "week", "semana", "понедельник", "вторник", "сред", "четверг", "пятниц", "суббот", "воскресень", "monday", "tuesday", "wednesday",
                "thursday", "friday", "saturday", "sunday", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo",
            ]),
            (.month, ["месяц", "month", "mes"]),
            (.year, ["год", "year", "año"]),
        ]
        return stems.first { $0.1.contains { word.hasPrefix($0) } }?.0
    }

    /// The interval in words such as "примерно каждые два часа" or "every other day". Nil as soon
    /// as a word is not understood: then the model's own reading counts. A guess here could remind
    /// every minute instead of every forty.
    static func interval(_ words: String) -> (Int, Repeat.Unit)? {
        let said = Words.split(words)
        for word in said {
            switch word {
            case "ежечасно", "hourly": return (1, .hour)
            case "ежедневно", "daily", "diariamente": return (1, .day)
            case "еженедельно", "weekly", "semanalmente": return (1, .week)
            case "ежемесячно", "monthly", "mensualmente": return (1, .month)
            case "ежегодно", "yearly", "annually", "anualmente": return (1, .year)
            default: break
            }
        }
        guard let from = said.firstIndex(where: { $0.hasPrefix("кажд") || ["every", "cada", "раз"].contains($0) }) else { return nil }
        var every: Int?
        var half = false // "two and a half hours"
        // The first unit after "every": "every day at 3 hours" is a day.
        for i in said.indices.dropFirst(from + 1) {
            let word = said[i], next = i + 1 < said.count ? said[i + 1] : "", third = i + 2 < said.count ? said[i + 2] : ""
            if let n = number(word) {
                switch every {
                case nil: every = n
                case let tens? where 20..<60 ~= tens && tens % 10 == 0 && n < 10: every = tens + n // "сорок пять"
                default: return nil // "1,5"
                }
            } else if let unit = unit(word) {
                let andAHalf = next == "and" && (third == "a" || third == "half")
                if half { return unit == .hour ? every.map { (60 * $0 + 30, .minute) } : nil }
                if andAHalf { return unit == .hour && every == nil ? (90, .minute) : nil }
                return (every ?? 1, unit)
            } else {
                switch word {
                case "с" where next == "половиной": half = true
                case "половиной": break
                case "and" where next == "a" && third == "half" && every != nil: half = true
                case "half" where half: break
                case "полчаса": return (30, .minute)
                case "полтора" where next.hasPrefix("час"), "полторы" where next.hasPrefix("час"): return (90, .minute)
                case "half", "media":
                    let hour = said[(i + 1)...].first { $0 != "a" && $0 != "an" }
                    return hour.flatMap(Self.unit) == .hour ? (30, .minute) : nil
                case "a", "an", "в", "примерно", "приблизительно", "где", "то", "около", "about", "around", "roughly": break
                default: return nil
                }
            }
        }
        return nil
    }

    /// "В три часа дня" as 03:00, or "at 10" as 22:00. Nil: nothing to correct.
    static func halfOfDay(_ words: String, _ time: String) -> String? {
        let parts = time.split(separator: ":")
        guard parts.count == 2, let hour = Int(parts[0]) else { return nil }
        let said = Words.split(words)
        func says(_ some: String...) -> Bool { said.contains(where: some.contains) }
        let pm = says("pm", "evening", "afternoon", "вечера", "вечером", "noche")
            || words.contains("la tarde") // not "más tarde", later
            || said.contains { $0.hasSuffix("pm") && Int($0.dropLast(2)) != nil }
            || words.contains("p.m.")
            || (says("дня") && !says("утра") && hour < 7)
        let right: Int
        switch hour {
        case 1...11 where pm: right = hour + 12
        case 13...23 where !pm && says(String(hour - 12)) && !says(String(hour)): right = hour - 12
        default: return nil
        }
        return String(format: "%02d:%@", right, String(parts[1]))
    }
}

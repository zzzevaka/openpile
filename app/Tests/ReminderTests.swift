import Foundation
import Testing
@testable import OpenPile

struct ReminderTests {
    let madrid = TimeZone(identifier: "Europe/Madrid")!

    func next(_ start: String, _ repeating: (Int, Repeat.Unit)?, after: String, _ n: Int) -> [String] {
        let repeating = repeating.map { Repeat(every: $0.0, unit: $0.1) }
        return Reminder.occurrences(LocalTime(start)!, repeating, after: LocalTime(after)!.moment(in: madrid), count: n, in: madrid)
            .map { String(LocalTime($0, in: madrid).text.prefix(16)) }
    }

    @Test func onceMeansOnce() {
        #expect(next("2026-12-13T09:00", nil, after: "2026-12-12T20:00", 5) == ["2026-12-13T09:00"])
        #expect(next("2026-12-13T09:00", nil, after: "2026-12-13T09:00", 5).isEmpty)
    }

    @Test func repeatsFromTheStartEvenYearsLater() {
        #expect(next("2026-12-13T09:00", (1, .day), after: "2026-12-01T00:00", 2) == ["2026-12-13T09:00", "2026-12-14T09:00"])
        #expect(next("2016-01-01T09:00", (1, .day), after: "2026-12-12T09:00", 1) == ["2026-12-13T09:00"])
        #expect(next("2016-01-31T09:00", (1, .month), after: "2026-12-12T10:00", 1) == ["2026-12-31T09:00"])
        #expect(next("2026-12-07T09:00", (2, .week), after: "2026-12-12T10:00", 1) == ["2026-12-21T09:00"])
    }

    @Test func shortMonthsAndYearsDoNotDrift() {
        #expect(next("2027-01-31T09:00", (1, .month), after: "2027-01-31T10:00", 3) == ["2027-02-28T09:00", "2027-03-31T09:00", "2027-04-30T09:00"])
        #expect(next("2024-02-29T09:00", (1, .year), after: "2026-12-12T10:00", 2) == ["2027-02-28T09:00", "2028-02-29T09:00"])
    }

    /// Clocks go forward on 28 March 2027 at 02:00.
    @Test func daysKeepTheClockTimeAndHoursAreReal() {
        #expect(next("2027-03-27T09:00", (1, .day), after: "2027-03-27T10:00", 2) == ["2027-03-28T09:00", "2027-03-29T09:00"])
        #expect(next("2027-03-28T01:00", (30, .minute), after: "2027-03-28T01:10", 3) == ["2027-03-28T01:30", "2027-03-28T03:00", "2027-03-28T03:30"])
        #expect(next("2027-03-28T01:00", (1, .hour), after: "2027-03-28T01:00", 2) == ["2027-03-28T03:00", "2027-03-28T04:00"])
        #expect(next("2027-03-27T02:30", (1, .day), after: "2027-03-27T10:00", 2) == ["2027-03-28T03:30", "2027-03-29T02:30"])
    }

    @Test func badTimesAreRefused() {
        for bad in ["tomorrow", "2026-12-13", "2026-02-30T09:00", "2026-12-13T25:00", "2026-12-13T09:00:x", ""] { #expect(LocalTime(bad) == nil, "\(bad)") }
        #expect(Reminder("2026-12-13T09:00", Repeat(every: 0, unit: .day)) == nil)
        #expect(LocalTime("2026-12-13T09:00:40")?.text == "2026-12-13T09:00:40")
    }
}

/// Said on Saturday, 12 December 2026, at 21:40 in Madrid.
struct SpokenTests {
    let madrid = TimeZone(identifier: "Europe/Madrid")!

    func resolve(_ s: Spoken) -> (at: String, again: Repeat?)? {
        s.resolve(said: LocalTime("2026-12-12T21:40")!.moment(in: madrid), in: madrid).map { ($0.0.text, $0.1) }
    }

    func resolve(_ s: Spoken, _ note: String) -> (at: String, again: Repeat?)? {
        var s = s
        s.check(note)
        return resolve(s)
    }

    func delay(_ amount: Int, _ unit: Repeat.Unit?) -> Spoken { Spoken(words: "x", when: .delay, amount: amount, unit: unit) }
    func clock(_ day: String, _ time: String, words: String = "x") -> Spoken { Spoken(words: words, when: .clock, day: day, time: time) }

    func answer(_ when: String, _ kind: Spoken.When, _ day: String, again: String = "", month: Int = 0, dayOfMonth: Int = 0, hour: Int = -1,
                amount: Int = 0, unit: String = "none", every: Int = 0, everyUnit: String = "none") -> Spoken.Answer {
        .init(when: when, again: again, kind: kind, day: day, month: month, dayOfMonth: dayOfMonth, hour: hour, minute: 0,
              amount: amount, unit: unit, every: every, everyUnit: everyUnit)
    }

    @Test func delaysCountFromTheMoment() {
        #expect(resolve(delay(30, .minute))?.at == "2026-12-12T22:10:00")
        #expect(resolve(delay(3, .hour))?.at == "2026-12-13T00:40:00")
        #expect(resolve(delay(2, .week))?.at == "2026-12-26T21:40:00")
        var morning = delay(2, .day)
        morning.time = "10:00"
        #expect(resolve(morning)?.at == "2026-12-14T10:00:00")
        var guess = delay(2, .hour)
        guess.words = ""
        for bad in [guess, delay(0, .minute), delay(5000, .day), delay(1, nil), Spoken()] { #expect(resolve(bad) == nil) }
    }

    @Test(arguments: [
        ("tomorrow", "2026-12-13"), ("aftertomorrow", "2026-12-14"), ("sat", "2026-12-12"), ("sun", "2026-12-13"), ("12-25", "2026-12-25"),
        ("25-12", "2026-12-25"), ("25.12", "2026-12-25"), ("today", "2026-12-12"), ("01-05", "2027-01-05"),
    ])
    func days(day: String, date: String) { #expect(resolve(clock(day, "23:00"))?.at == "\(date)T23:00:00") }

    @Test func whatWasNotSaidIsFilledIn() {
        #expect(resolve(clock("mon", "18:30"))?.at == "2026-12-14T18:30:00")
        #expect(resolve(clock("mon", ""))?.at == "2026-12-14T09:00:00")
        #expect(resolve(clock("sat", "09:00"))?.at == "2026-12-19T09:00:00", "this Saturday's 9:00 has passed")
        #expect(resolve(clock("", "22:00"))?.at == "2026-12-12T22:00:00", "still ahead today")
        #expect(resolve(clock("", "09:00"))?.at == "2026-12-13T09:00:00", "today it has passed")
        #expect(resolve(clock("", "")) == nil && resolve(clock("soon", "x")) == nil)
    }

    @Test func leadTimeCountsBackFromTheEvent() {
        func before(_ unit: Repeat.Unit, _ day: String, _ time: String) -> String? {
            resolve(Spoken(words: "x", when: .before, amount: 1, unit: unit, day: day, time: time))?.at
        }
        #expect(before(.hour, "thu", "12:00") == "2026-12-17T11:00:00")
        #expect(before(.day, "fri", "") == "2026-12-17T09:00:00")
        #expect(before(.hour, "", "") == nil, "before what?")
    }

    @Test func aRepeatWithoutAnHourStillStarts() {
        func every(_ n: Int, _ unit: Repeat.Unit, said: String = "y") -> String? {
            resolve(Spoken(words: "x", repeatWords: said, when: .clock, every: n, repeatUnit: unit))?.at
        }
        #expect(every(1, .day) == "2026-12-13T09:00:00" && every(1, .week) == "2026-12-13T09:00:00")
        #expect(every(3, .hour) == "2026-12-13T00:40:00" && every(30, .minute) == "2026-12-12T22:10:00")
        #expect(every(1, .day, said: "") == nil, "nothing said, nothing set")
        #expect(resolve(Spoken(words: "x", repeatWords: "y", when: .clock, every: 14, repeatUnit: .day))?.again == Repeat(every: 2, unit: .week))
    }

    @Test func whatSmallModelsLeaveOutIsRepaired() {
        let hourly = Spoken(words: "every hour", repeatWords: "every hour", when: .delay, amount: 1, unit: .hour)
        #expect(resolve(hourly, "Remind me every hour")?.again == Repeat(every: 1, unit: .hour))
        var friday = clock("fri", "18:00")
        friday.repeatWords = "каждую пятницу"
        #expect(resolve(friday, "Каждую пятницу в 18:00")?.again == Repeat(every: 1, unit: .week))
        let unquoted = Spoken(when: .clock, every: 1, repeatUnit: .day)
        #expect(resolve(unquoted, "напоминай каждый день")?.at == "2026-12-13T09:00:00")
        #expect(resolve(unquoted, "напомни про отчёт") == nil, "an invented repeat")
        var vague = clock("tomorrow", "10:00")
        vague.repeatWords = "каждые несколько дней"
        let once = resolve(vague, "напоминай каждые несколько дней")
        #expect(once?.at == "2026-12-13T09:00:00" && once?.again == nil, "no guess")
        let tomorrow = Spoken(words: "tomorrow every hour", repeatWords: "every hour", when: .delay, amount: 1, unit: .hour)
        let later = resolve(tomorrow, "remind me tomorrow every hour")
        #expect(later?.at == "2026-12-13T09:00:00" && later?.again == Repeat(every: 1, unit: .hour))
    }

    @Test(arguments: [
        ("примерно каждый час", 1, Repeat.Unit.hour), ("каждые два часа", 2, .hour), ("раз в 3 часа", 3, .hour), ("каждые полчаса", 30, .minute),
        ("каждые полтора часа", 90, .minute), ("каждые 15 минут", 15, .minute), ("раз в две недели", 2, .week), ("каждую пятницу в 18:00", 1, .week),
        ("каждый день в 3 часа", 1, .day), ("каждое утро", 1, .day), ("каждый месяц", 1, .month), ("каждый год", 1, .year),
        ("every year on 25 December", 1, .year), ("cada dos años", 2, .year), ("annually", 1, .year), ("every half an hour", 30, .minute),
        ("every hour and a half", 90, .minute), ("every other day", 2, .day), ("every Monday at 10", 1, .week), ("cada dos horas", 2, .hour),
        ("cada media hora", 30, .minute), ("каждые сорок минут", 40, .minute), ("каждые сорок пять минут", 45, .minute),
        ("every twenty-five minutes", 25, .minute), ("каждые семь дней", 7, .day), ("раз в день", 1, .day), ("каждую вторую среду", 2, .week),
        ("ежедневно в 9", 1, .day), ("каждые два с половиной часа", 150, .minute), ("every two and a half hours", 150, .minute),
    ])
    func intervals(words: String, every: Int, unit: Repeat.Unit) {
        let found = SpokenWords.interval(words)
        #expect(found?.0 == every && found?.1 == unit)
    }

    @Test(arguments: [
        "every two and a half days", "every 1.5 hours", "каждые сто минут", "каждые несколько минут", "каждое 5 число", "каждый раз", "every",
        "every now and then", "завтра",
    ])
    func noGuesses(words: String) { #expect(SpokenWords.interval(words) == nil) }

    @Test func hoursAreInTheRightHalfOfTheDay() {
        for (words, time, right) in [
            ("в три часа дня", "03:00", "15:00"), ("every monday at 10", "22:00", "10:00"), ("at 8:30pm", "08:30", "20:30"),
            ("a las ocho de la tarde", "08:00", "20:00"), ("at 8 pm", "08:00", "20:00"),
        ] { #expect(SpokenWords.halfOfDay(words, time) == right, "\(words)") }
        for (words, time) in [
            ("más tarde, a las 9", "09:00"), ("через два дня в 5 утра", "05:00"), ("в 22:00", "22:00"), ("at 10 pm", "22:00"), ("завтра вечером", "19:00"),
            ("в 9 утра", "09:00"), ("noon", "12:00"), ("", ""),
        ] { #expect(SpokenWords.halfOfDay(words, time) == nil, "\(words)") }
    }

    @Test func theDayInTheWords() {
        let days: [(String, String?)] = [
            ("в воскресенье", "sun"), ("next friday", "fri"), ("cada lunes a las 9", "mon"), ("послезавтра в 15:00", "aftertomorrow"),
            ("25 декабря в полдень", "12-25"), ("december 5 at 10", "12-05"), ("el 3 de mayo", "05-03"), ("may the server rest on monday", "mon"),
            ("monday or tuesday", nil), ("завтра", nil), ("средний", nil), ("", nil),
        ]
        for (words, day) in days { #expect(SpokenWords.day(words) == day, "\(words)") }
        let length = SpokenWords.length("поставил чай, напомни через 25 минут")
        #expect(length?.0 == 25 && length?.1 == .minute && SpokenWords.length("begin again") == nil)
        #expect(SpokenWords.saysTomorrow("mañana cada dos horas") && !SpokenWords.saysTomorrow("por la mañana") && !SpokenWords.saysTomorrow("послезавтра"))
    }

    @Test func daysInFigures() {
        for (words, day) in [
            ("birthday on 04.10. remind me every year", "10-04"), ("4.10", "10-04"), ("день рождения 04.10.1990", "10-04"), ("напомни 20.12 в 12:00", "12-20"),
            ("on 12.25 at 9", "12-25"), ("4/10", "10-04"), ("12/25", "12-25"), ("04/10/26", "10-04"),
            ("at 10.30", nil), ("в 9.05", nil), ("в 23.30", nil), ("1.5 hours", nil), ("version 2.10.3", nil), ("$4.10", nil), ("за 12.10 руб", nil), ("24/7", nil),
            ("04.10 or 05.10", nil), ("10:04", nil), ("31.02", nil), ("http://x.com/4/10", nil),
        ] as [(String, String?)] { #expect(SpokenWords.date(words, dayFirst: true) == day, "\(words)") }
        #expect(SpokenWords.date("4/10", dayFirst: false) == "04-10" && SpokenWords.date("04.10", dayFirst: false) == "10-04")
    }

    /// The day is in the note, not in the words that ask to be reminded.
    @Test func whatComesBackEveryYearHasItsDay() {
        let note = "Anya’s birthday on 04.10. Remind me every year at 10", yearly = Repeat(every: 1, unit: .year)
        let when = "every year at 10", again = "every year"
        for a in [
            answer(when, .clock, "none", again: again, hour: 10, every: 1, everyUnit: "year"), // the model has missed it
            answer(when, .clock, "today", again: again, hour: 10, every: 1, everyUnit: "year"),
            answer(when, .clock, "date", again: again, month: 4, dayOfMonth: 10, hour: 10, every: 1, everyUnit: "year"), // turned round
            answer(when, .delay, "none", again: again, hour: 10, every: 1, everyUnit: "year"),
            answer("", .none, "none", again: again, hour: 10, every: 1, everyUnit: "year"),
        ] {
            let found = resolve(Spoken(a, in: note))
            #expect(found?.at == "2027-10-04T10:00:00" && found?.again == yearly, "\(a)")
        }
        // A day that is not that of the reminder.
        #expect(resolve(Spoken(answer("tomorrow at 9", .clock, "tomorrow", hour: 9), in: "Invoice of 04.10, remind me tomorrow at 9"))?.at == "2026-12-13T09:00:00")
        #expect(resolve(Spoken(answer("at 23", .clock, "none", hour: 23), in: "Invoice of 04.10, remind me at 23"))?.at == "2026-12-12T23:00:00")
    }

    @Test func oneNamedHour() {
        #expect(SpokenWords.hour("dentista a las 9:30, recuérdamelo una hora antes") == "09:30")
        #expect(SpokenWords.hour("train at 8pm.") == "20:00")
        for none in ["at 5 or at 6", "look at Tom", "at 25", "at", ""] { #expect(SpokenWords.hour(none) == nil, "\(none)") }
    }

    /// As the model has answered.
    @Test func answersAreReadAgain() {
        func at(_ a: Spoken.Answer, _ note: String) -> (at: String, again: Repeat?)? { resolve(Spoken(a, in: note)) }
        let hourly = Repeat(every: 1, unit: .hour)
        #expect(at(answer("on 25 December", .clock, "date", month: 12, dayOfMonth: 25, hour: 10), "Remind me on 25 December at 10 to call grandma")?.at
            == "2026-12-25T10:00:00")
        let weekly = at(answer("tomorrow", .clock, "tomorrow", again: "tomorrow", every: 1, everyUnit: "week"), "Remind me tomorrow to book a dentist")
        #expect(weekly?.at == "2026-12-13T09:00:00" && weekly?.again == nil, "an invented repeat")
        #expect(at(answer("every other day", .none, "none", again: "every other day"), "Remind me every other day to water the plants")?.again
            == Repeat(every: 2, unit: .day))
        let monday = at(answer("tomorrow every hour", .clock, "tomorrow", again: "every Monday", every: 1, everyUnit: "week"),
                        "Remind me tomorrow every hour to check the server")
        #expect(monday?.at == "2026-12-13T09:00:00" && monday?.again == hourly)
        #expect(at(answer("every two days at 8 pm", .clock, "monday", hour: 20), "Starting Monday at 8 remind me every two days to water the plants")?.at
            == "2026-12-14T08:00:00")
        #expect(at(answer("on Friday", .clock, "friday", hour: 20), "Remind me on Friday to call Tom")?.at == "2026-12-18T09:00:00")
        #expect(at(answer("two hours before", .delay, "wednesday", hour: 14, amount: 2, unit: "minute"),
                   "Dentist on Wednesday at 4 pm, remind me two hours before")?.at == "2026-12-16T14:00:00")
        #expect(at(answer("en dos horas", .delay, "none", amount: 2, unit: "minute"), "Recuérdame en dos horas llamar a Carlos")?.at == "2026-12-12T23:40:00")
        #expect(at(answer("on Friday evening", .clock, "friday"), "Remind me on Friday evening to pay rent")?.at == "2026-12-18T19:00:00")
        #expect(at(answer("mañana a las 9", .clock, "monday"), "Recuérdame mañana a las 9 llamar a Luis")?.at == "2026-12-13T09:00:00")
        #expect(at(answer("the day after tomorrow", .clock, "aftertomorrow"), "Remind me the day after tomorrow to call")?.at == "2026-12-14T09:00:00")
        #expect(at(answer("tomorrow morning", .clock, "tomorrow"), "Meeting at 5 pm on Monday, remind me tomorrow morning to prepare")?.at
            == "2026-12-13T09:00:00", "the meeting's hour is not the reminder's")
    }
}

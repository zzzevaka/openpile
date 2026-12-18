import Foundation

/// What Apple's model is asked, and how its answers are checked.
enum Prompts {
    /// The context of the model is small.
    private static func shortened(_ text: String) -> String { String(text.prefix(4000)) }

    struct Question {
        var system: String
        var user: String
    }

    // MARK: Cards

    /// What to ask for the card of a note. `tags`: those in use, the most used first.
    static func card(for job: Job, tags: [String]) -> Question {
        let words = shortened(job.ownWords), seen = shortened(job.pictureText)
        let source = words.isEmpty ? seen : words
        var rule = languageRule(source)
        if mentionsReminder(words) {
            rule += #" The request to be reminded and its time are stored separately: the title and the description name only the task itself, "#
                + #"without "remind", "reminder", "every hour", "tomorrow" and the like. "#
                + #""Remind me every hour to call Tom" has the title "Call Tom" and the description ""."#
        }
        let about: String
        if !seen.isEmpty {
            let comment = words.isEmpty ? "Here is a screenshot the user captured:" : """
                The user captured the screenshot below and commented on it:

                \(words)

                The comment says why it matters or what to do with it: base the title and description on it first, write in its language, \
                and take the details from the screenshot.
                """
            about = """
                \(comment)

                You do not see the screenshot itself, only the text that was read in it, line by line. \
                Do not say what it is a screenshot of or what else it shows, unless the text says so:
                \(seen)
                """
        } else {
            about = "Here is \(job.text == nil ? "a voice memo transcript" : "a text note"):\n\n\(words)"
        }
        // The rule again at the end: small models follow what they have read last.
        return Question(system: system(tags: Array(tags.prefix(50)), rule: rule), user: "\(about)\n\n(\(rule))")
    }

    private static func languageRule(_ text: String) -> String {
        guard let name = NoteLanguage.name(of: text) else { return "Write title, description and tags in the language of the note, do not translate it." }
        return "The note is in \(name): write title, description and tags in \(name)."
    }

    enum Checked: Equatable {
        case keep(Card)
        /// The card is a translation: ask again with this message.
        case askAgain(String)
    }

    /// Small models translate now and then. Such a card is asked for once more. If a note is
    /// translated again, the card is dropped: the note itself is a better title. What is in a
    /// picture is not shown otherwise, so there a translated title beats none.
    static func check(_ answer: String, for job: Job, retried: Bool) throws -> Checked {
        var card = try parse(answer, as: Card.self).normalized
        let words = job.ownWords, seen = job.pictureText
        // "OK" as a comment says nothing about the language, nor do a word or two in a picture.
        let aboutPicture = !seen.isEmpty && words.count(where: \.isLetter) < 8
        let source = aboutPicture ? seen : words
        card.tags.removeAll { NoteLanguage.isStray($0, in: source) }
        let unsure = !seen.isEmpty && (retried || source.count(where: \.isLetter) < (aboutPicture ? 30 : 0))
        if !unsure, !NoteLanguage.sameScript(source, "\(card.title) \(card.description)") {
            if !retried { return .askAgain("This is a translation. \(languageRule(source)) Return the card again.") }
            (card.title, card.description) = ("", "")
            card.tags.removeAll { !NoteLanguage.sameScript(source, $0) }
        }
        // With little to go on, a small model writes about something else, taken from an example it once read.
        let said = "\(words) \(seen)"
        if !grounded(card.title, in: said) { card = Card() }
        if !grounded(card.description, in: said) { card.description = "" }
        // The card shows the note itself: a description that only repeats it says nothing.
        if Words.same(card.description, words) || Words.same(card.description, card.title) { card.description = "" }
        return .keep(card)
    }

    /// Whether a text of the model shares a word with what the user captured, or has none to share. Words are
    /// compared by their start, so that "звонок" goes with "позвонить" only if a stem is the same: "call" and
    /// "calling", "contract" and "contracts" are alike, "barber" and "pal" are not.
    static func grounded(_ text: String, in source: String) -> Bool {
        func stems(_ text: String) -> Set<String> {
            Set(text.lowercased().split { !$0.isWordPart }.filter { $0.count >= 3 }.map { String($0.prefix(4)) })
        }
        let mine = stems(text)
        return mine.isEmpty || !mine.isDisjoint(with: stems(source))
    }

    /// The JSON in an answer; a model may put words or ``` around it.
    static func parse<T: Decodable>(_ answer: String, as: T.Type) throws -> T {
        guard let from = answer.firstIndex(of: "{"), let to = answer.lastIndex(of: "}"), from < to else { throw CoreError(message: "bad answer: \(answer)") }
        return try JSONDecoder().decode(T.self, from: Data(answer[from...to].utf8))
    }

    private static func system(tags: [String], rule: String) -> String {
        #"""
        You turn a quick personal capture (a note, a screenshot or a voice memo transcript) into an inbox card.

        Use only what the capture says or shows. Never add a reason, a purpose, a person, a name, a date or any other detail that is not there. A capture that says little gets a card that says little: a greeting stays a greeting. When in doubt, leave it out.

        Return JSON only, following the schema:
        - "title": a short, specific title, at most 8 words. No quotes, no trailing period. Name the concrete subject (what app, what topic, what task), not the medium ("Screenshot of…" is bad). For a task, the task itself in the user's words.
        - "description": what the capture says, shorter, in 1–3 sentences; only facts from it (names, numbers, dates, URLs). If the title already says everything, as with most short notes, return "".
        - "tags": 1–4 short topic tags, lowercase unless a proper noun. Prefer tags from the existing tag list when they fit; add new ones only when none fit.

        Never translate. \#(rule)

        Existing tags: \#(tags.isEmpty ? "(none yet)" : tags.joined(separator: ", "))
        """#
    }

    // MARK: Reminders

    /// What to ask about a reminder; the answer is a `Spoken.Answer`. Nil if the words mention none.
    static func reminder(_ words: String) -> Question? { mentionsReminder(words) ? Question(system: reminder, user: shortened(words)) : nil }

    /// Cheap check before asking the model: stems of "remind", "напомни", "напоминание", "recuérdame", "recordatorio".
    static func mentionsReminder(_ text: String) -> Bool {
        // "Напоминаем, что…" is how companies write to the user. Only such forms: speech
        // recognition also hears "напоминаем мне" for "напоминай мне".
        var text = text.lowercased()
        for form in ["напоминаем, что", "напоминаем что", "напоминаем вам", "напоминаем о", "напоминаем:"] { text = text.replacing(form, with: "") }
        return ["remind", "напомн", "напомин", "recuerd", "recuérd", "recordar", "recordator"].contains { text.contains($0) }
    }

    private static let reminder = #"""
        The user wrote or dictated a note. Report whether it asks to be reminded, and when. Report only what the note says, never guess.

        - when: the words of the note that say when to remind, copied. Empty if there are none
        - again: the words that ask for it again and again ("every Monday", "cada día"), copied. Empty if it is once; "tomorrow" and "on Monday" are once
        - kind: "none" = no request with a time, or only a story; "delay" = a time from now ("in two hours"); "clock" = a day or an hour ("tomorrow", "on Friday at 5"); "before" = some time before an event, whose day and hour go to day, hour and minute
        - amount, unit: the delay, or how long before. An hour and a half is 90 minute. 0 and "none" if there is none
        - day: the day of the reminder or event, "none" if no day is said; "date" = a day of a month, which goes to month and dayOfMonth, otherwise these are 0
        - hour, minute: in 24 hours, 4 pm is 16. Morning 9, noon 12, afternoon 14, evening 19. -1 and 0 if no hour is said
        - every, everyUnit: how often, only if again is not empty, otherwise 0 and "none". Every half an hour is 30 minute

        "Remind me to email Tom" {"when":"","again":"","kind":"none","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
        "Pay the bill, remind me tomorrow morning" {"when":"tomorrow morning","again":"","kind":"clock","day":"tomorrow","month":0,"dayOfMonth":0,"hour":9,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
        "Remind me on Friday to water the plants" {"when":"on Friday","again":"","kind":"clock","day":"friday","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
        "Recuérdame el 3 de mayo a las 18:30 llamar a Luis" {"when":"el 3 de mayo a las 18:30","again":"","kind":"clock","day":"date","month":5,"dayOfMonth":3,"hour":18,"minute":30,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
        "The cake is in, remind me in 40 minutes" {"when":"in 40 minutes","again":"","kind":"delay","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":40,"unit":"minute","every":0,"everyUnit":"none"}
        "Train on Saturday at 3 pm, remind me an hour before" {"when":"an hour before","again":"","kind":"before","day":"saturday","month":0,"dayOfMonth":0,"hour":15,"minute":0,"amount":1,"unit":"hour","every":0,"everyUnit":"none"}
        "Remind me every Monday at 8 pm" {"when":"every Monday at 8 pm","again":"every Monday","kind":"clock","day":"monday","month":0,"dayOfMonth":0,"hour":20,"minute":0,"amount":0,"unit":"none","every":1,"everyUnit":"week"}
        "Recuérdame cada 3 horas beber agua" {"when":"cada 3 horas","again":"cada 3 horas","kind":"delay","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":3,"unit":"hour","every":3,"everyUnit":"hour"}
        "That song reminded me of summer" {"when":"","again":"","kind":"none","day":"none","month":0,"dayOfMonth":0,"hour":-1,"minute":0,"amount":0,"unit":"none","every":0,"everyUnit":"none"}
        """#
}

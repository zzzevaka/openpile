import Foundation
import FoundationModels
import NaturalLanguage

/// The language of a note. Its card is to be in it, whatever the app's own is.
enum NoteLanguage {
    /// False if the text is clearly in a language that the model does not know: such a note is kept
    /// as it is. Asked anyway, the model answers some of them, with wrong reminders.
    static func isKnown(_ text: String) -> Bool {
        let recognizer = NLLanguageRecognizer()
        recognizer.processString(text)
        let known = Set(SystemLanguageModel.default.supportedLanguages.compactMap(\.languageCode))
        // Together, since of two or three words it cannot tell Russian from Kazakh, or Polish from Croatian.
        let unknown = recognizer.languageHypotheses(withMaximum: 3).filter { language, _ in
            !known.contains { $0 == Locale.Language(identifier: language.rawValue).languageCode }
        }
        return unknown.values.reduce(0, +) <= 0.8
    }

    /// English name of the language of a text, also a short one: it is one of those that the
    /// model knows. Told its name, the model translates less.
    static func name(of text: String) -> String? {
        let recognizer = NLLanguageRecognizer()
        recognizer.languageConstraints = [.english, .spanish, .french, .german, .italian, .portuguese]
        recognizer.languageHints = [.english: 0.5, .spanish: 0.3]
        recognizer.processString(text)
        return recognizer.dominantLanguage.flatMap { Locale(identifier: "en").localizedString(forLanguageCode: $0.rawValue) }
    }

    private enum Script { case latin, cyrillic, other }

    /// The script of most letters. Names and terms in another one do not change it.
    private static func script(_ text: String) -> Script? {
        var counts: [Script: Int] = [:]
        for c in text.unicodeScalars where c.properties.isAlphabetic {
            counts[0x41...0x24F ~= c.value ? .latin : 0x400...0x52F ~= c.value ? .cyrillic : .other, default: 0] += 1
        }
        return counts.max { $0.value < $1.value }?.key
    }

    /// False if the text has been translated into a language of another script. A text that mixes
    /// scripts itself proves nothing, and neither does one without letters.
    static func sameScript(_ source: String, _ text: String) -> Bool {
        guard let a = script(source), let b = script(text) else { return true }
        return a == b || isMixed(source)
    }

    /// Whether a tag is in a script that has nothing to do with the note. Latin is at home
    /// everywhere, as in "grafana".
    static func isStray(_ tag: String, in source: String) -> Bool { script(tag) == .other && script(source) != .other }

    private static func isMixed(_ text: String) -> Bool {
        let letters = text.unicodeScalars.filter(\.properties.isAlphabetic)
        let latin = letters.count { 0x41...0x24F ~= $0.value }
        return latin > 0 && letters.count / 4...letters.count - letters.count / 4 ~= latin
    }
}

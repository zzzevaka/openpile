import FoundationModels
import NaturalLanguage

/// One conversation with a language model. The answers are JSON, the core checks them.
protocol CardModel {
    func card(_ message: String) async throws -> String
    func reminder(_ message: String) async throws -> String
}

/// The system's own language model, with the prompts of crates/prompts.
struct AppleModel: CardModel {
    static var isReady: Bool { SystemLanguageModel.default.isAvailable }

    /// Why there are no cards.
    enum Problem: Equatable {
        case off, downloading, unsupportedDevice
        /// Apple Intelligence cannot be turned on in this language of the iPhone.
        case language(String)
    }

    static var problem: Problem? {
        switch SystemLanguageModel.default.availability {
        case .available: return nil
        case .unavailable(.modelNotReady): return .downloading
        case .unavailable(.deviceNotEligible): return .unsupportedDevice
        default:
            let system = Locale(identifier: Locale.preferredLanguages.first ?? "en-US")
            if SystemLanguageModel.default.supportsLocale(system) { return .off }
            let code = system.language.languageCode?.identifier ?? ""
            return .language(Locale(identifier: "en").localizedString(forLanguageCode: code) ?? code)
        }
    }

    private let session: LanguageModelSession

    init(instructions: String) { session = LanguageModelSession(instructions: instructions) }

    @Generable
    struct CardAnswer {
        var title: String
        var description: String
        @Guide(.maximumCount(4)) var tags: [String]
    }

    @Generable
    enum Kind: String { case none, delay, clock, before }
    @Generable
    enum Unit: String { case none, minute, hour, day, week, month }
    @Generable
    enum Day: String { case none, today, tomorrow, aftertomorrow, monday, tuesday, wednesday, thursday, friday, saturday, sunday, date }

    /// Explained in crates/prompts/prompts/reminder.apple.v1.md. The quotes come first:
    /// without them the model invents the rest.
    @Generable
    struct ReminderAnswer {
        var when: String
        var again: String
        var kind: Kind
        var day: Day
        @Guide(.range(0...12)) var month: Int
        @Guide(.range(0...31)) var dayOfMonth: Int
        @Guide(.range(-1...23)) var hour: Int
        @Guide(.range(0...59)) var minute: Int
        var amount: Int
        var unit: Unit
        var every: Int
        var everyUnit: Unit
    }

    /// The name of the language if it is clearly one that the model does not know.
    static func unknownLanguage(of text: String) -> String? {
        let recognizer = NLLanguageRecognizer()
        recognizer.processString(text)
        let known = Set(SystemLanguageModel.default.supportedLanguages.compactMap(\.languageCode))
        // Together, since of two or three words it cannot tell Russian from Kazakh, or Polish from Croatian.
        let unknown = recognizer.languageHypotheses(withMaximum: 3).filter { language, _ in
            !known.contains { $0 == Locale.Language(identifier: language.rawValue).languageCode }
        }
        guard unknown.values.reduce(0, +) > 0.8, let likeliest = unknown.max(by: { $0.value < $1.value })?.key else { return nil }
        return Locale(identifier: "en").localizedString(forLanguageCode: likeliest.rawValue)
    }

    /// English name of the language of a text, also a short one: it is one of those that the
    /// model knows. Told its name, the model translates less.
    static func language(of text: String) -> String? {
        let recognizer = NLLanguageRecognizer()
        recognizer.languageConstraints = [.english, .spanish, .french, .german, .italian, .portuguese]
        recognizer.languageHints = [.english: 0.5, .spanish: 0.3]
        recognizer.processString(text)
        return recognizer.dominantLanguage.flatMap { Locale(identifier: "en").localizedString(forLanguageCode: $0.rawValue) }
    }

    func card(_ message: String) async throws -> String {
        try await session.respond(to: message, generating: CardAnswer.self, options: GenerationOptions(temperature: 0.2)).rawContent.jsonString
    }

    func reminder(_ message: String) async throws -> String {
        try await session.respond(to: message, generating: ReminderAnswer.self, options: GenerationOptions(samplingMode: .greedy)).rawContent.jsonString
    }

    /// It will not answer this, however often it is asked: refused, too long, or a language it does not know.
    static func isFinal(_ error: any Error) -> Bool {
        if #available(iOS 27, macOS 27, *), let error = error as? LanguageModelError {
            switch error {
            case .guardrailViolation, .refusal, .unsupportedLanguageOrLocale, .contextSizeExceeded: return true
            default: return false
            }
        }
        switch error as? LanguageModelSession.GenerationError {
        case .guardrailViolation, .refusal, .unsupportedLanguageOrLocale, .exceededContextWindowSize: return true
        default: return false
        }
    }
}

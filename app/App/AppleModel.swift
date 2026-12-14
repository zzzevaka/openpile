import Foundation
import FoundationModels

/// One conversation with a language model. The answers are JSON, checked in `Prompts` and `Spoken`.
protocol CardModel {
    func card(_ message: String) async throws -> String
    func reminder(_ message: String) async throws -> String
}

/// The system's own language model, with the prompts of `Prompts`.
struct AppleModel: CardModel {
    static var isReady: Bool { SystemLanguageModel.default.isAvailable }

    /// Why there are no cards.
    enum Problem: Equatable {
        case off, downloading, unsupportedDevice
        /// Apple Intelligence cannot be turned on in this language of the system.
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
            return .language(Locale.current.localizedString(forLanguageCode: code) ?? code)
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
    enum Unit: String { case none, minute, hour, day, week, month, year }
    @Generable
    enum Day: String { case none, today, tomorrow, aftertomorrow, monday, tuesday, wednesday, thursday, friday, saturday, sunday, date }

    /// Explained in `Prompts.reminder`. The quotes come first:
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

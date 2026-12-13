import FoundationModels

/// The system's own language model, with the prompts of crates/prompts.
struct AppleModel {
    static var isReady: Bool { SystemLanguageModel.default.isAvailable }

    private let session: LanguageModelSession

    init(instructions: String) { session = LanguageModelSession(instructions: instructions) }

    @Generable
    struct CardAnswer {
        var title: String
        var description: String
        @Guide(.maximumCount(4)) var tags: [String]
    }

    @Generable
    enum When: String { case none, delay, clock, before }
    @Generable
    enum Unit: String { case minute, hour, day, week, month }

    /// `Spoken` in crates/core. The letters are explained in the prompt. The quotes come
    /// first: without them the model invents repeats.
    @Generable
    struct ReminderAnswer {
        var a: String
        var b: String
        var c: When
        var d: Int?
        var e: Unit?
        var f: String?
        var g: String?
        var h: Int?
        var i: Unit?
    }

    /// The answers are JSON, the core checks them.
    func card(_ message: String) async throws -> String {
        try await session.respond(to: message, generating: CardAnswer.self, options: GenerationOptions(temperature: 0.2)).rawContent.jsonString
    }

    func reminder(_ message: String) async throws -> String {
        try await session.respond(to: message, generating: ReminderAnswer.self, options: GenerationOptions(sampling: .greedy)).rawContent.jsonString
    }

    /// Worth another try later.
    static func isTemporary(_ error: any Error) -> Bool {
        if #available(iOS 27, *), let error = error as? LanguageModelError {
            switch error {
            case .rateLimited, .timeout: return true
            default: return false
            }
        }
        switch error as? LanguageModelSession.GenerationError {
        case .rateLimited, .concurrentRequests, .assetsUnavailable: return true
        default: return false
        }
    }
}

import AppIntents

/// What the app shows as soon as it is open.
enum Launch: String {
    case note, voice, picture

    /// For the widgets, which are links.
    var url: URL { URL(string: "putonstack://\(rawValue)")! }
    init?(url: URL) { self.init(rawValue: url.host() ?? "") }
}

@MainActor @Observable
final class Launcher {
    static let shared = Launcher()
    var pending: Launch?
}

// For the Action button, Shortcuts and Control Center. `perform` runs in the app.

struct NewNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "New Note"
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Launcher.shared.pending = .note
        return .result()
    }
}

struct RecordVoiceIntent: AppIntent {
    static let title: LocalizedStringResource = "Record Voice Note"
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Launcher.shared.pending = .voice
        return .result()
    }
}

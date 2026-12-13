import AppIntents

/// For the Action button, Shortcuts and Siri: the window for a new note, with its buttons for
/// dictation and a picture. The system has no such window of its own, so this opens the app.
struct NewNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "New Note"
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Launcher.shared.newNote = true
        return .result()
    }
}

struct Shortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: NewNoteIntent(), phrases: ["New note in \(.applicationName)"], shortTitle: "New Note", systemImageName: "square.and.pencil")
    }
}

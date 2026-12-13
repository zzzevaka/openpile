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

/// Without opening the app: Siri asks for the text. Phrases cannot contain it.
struct SaveNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "Save Note"
    static let supportedModes: IntentModes = .background

    @Parameter(title: "Text", requestValueDialog: "What to remember?") var text: String

    @MainActor func perform() async throws -> some ProvidesDialog {
        try Stack.shared.add(text: text)
        return .result(dialog: "Saved")
    }
}

struct Shortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: SaveNoteIntent(),
            phrases: ["\(.applicationName)", "Save to \(.applicationName)", "Add to \(.applicationName)", "Remember in \(.applicationName)"],
            shortTitle: "Save Note",
            systemImageName: "square.stack.3d.up"
        )
        AppShortcut(intent: NewNoteIntent(), phrases: ["New note in \(.applicationName)"], shortTitle: "New Note", systemImageName: "square.and.pencil")
    }
}

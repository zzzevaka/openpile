import AppIntents

// For Shortcuts and Siri, without opening the app.

struct SaveNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "Save Note"

    @Parameter(title: "Text", requestValueDialog: "What to remember?") var text: String

    @MainActor func perform() async throws -> some IntentResult {
        try Stack.shared.add(.text, text: text)
        return .result()
    }
}

/// With "Take Screenshot" before it in a shortcut: a screenshot with one press of the Action button.
struct SaveScreenshotIntent: AppIntent {
    static let title: LocalizedStringResource = "Save Screenshot"

    @Parameter(title: "Image", supportedContentTypes: [.image]) var image: IntentFile
    @Parameter(title: "Comment") var comment: String?

    @MainActor func perform() async throws -> some IntentResult {
        let type = image.type?.preferredFilenameExtension ?? "png"
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).\(type)")
        try image.data.write(to: file)
        try Stack.shared.add(.screenshot, text: comment, file: file)
        return .result()
    }
}

struct Shortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: NewNoteIntent(), phrases: ["New note in \(.applicationName)"], shortTitle: "New Note", systemImageName: "square.and.pencil")
        AppShortcut(intent: RecordVoiceIntent(), phrases: ["Record a note in \(.applicationName)"], shortTitle: "Record Voice", systemImageName: "mic")
        AppShortcut(intent: SaveNoteIntent(), phrases: ["Save a note to \(.applicationName)"], shortTitle: "Save Note", systemImageName: "text.badge.plus")
        AppShortcut(intent: SaveScreenshotIntent(), phrases: ["Save a screenshot to \(.applicationName)"], shortTitle: "Save Screenshot", systemImageName: "camera.viewfinder")
    }
}

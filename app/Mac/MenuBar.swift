import SwiftUI

struct MenuBar: View {
    @Environment(AppController.self) private var app
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        item("Show the stack", .stack, app.showStack)
        Divider()
        item("New note", .note, app.newNote)
        item(app.draft.recorder.isRecording ? "Finish recording" : "Record voice", .record, app.record)
        item("Screenshot", .screenshot, app.screenshot)
        Divider()
        Button("Settings…") {
            openSettings()
            NSApp.activate()
        }
        .keyboardShortcut(",")
        Button("Quit") { NSApp.terminate(nil) }.keyboardShortcut("q")
    }

    /// Shows its hotkey, which works everywhere.
    private func item(_ title: LocalizedStringKey, _ action: Hotkeys.Action, _ run: @escaping () -> Void) -> some View {
        Button(title, action: run).keyboardShortcut(app.hotkeys.keys[action]?.shortcut)
    }
}

struct MenuBarIcon: View {
    @Environment(AppController.self) private var app
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        let recorder = app.draft.recorder
        HStack {
            Image("MenuBar")
            if recorder.isRecording { Text("● \(Duration.seconds(recorder.seconds.rounded(.down)).formatted(.time(pattern: .minuteSecond)))").monospacedDigit() }
        }
        .accessibilityLabel("Put On Stack")
        .onAppear { app.openWindow = openWindow }
    }
}

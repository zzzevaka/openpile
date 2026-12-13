import SwiftUI

struct SettingsView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        @Bindable var stack = stack
        NavigationStack {
            Form {
                Missing()
                Section {
                    Picker("Model", selection: $stack.model) {
                        ForEach(CardModelChoice.allCases) { Text($0.name) }
                    }
                    ForEach(CardModelChoice.allCases.filter { $0 != stack.model && $0.file?.isReady == true }) { unused in
                        Button("Delete \(unused.name) from the iPhone", role: .destructive) { unused.file?.delete() }
                    }
                } header: {
                    Text("Titles, tags and reminders")
                } footer: {
                    if stack.model != .apple { Text("This model works only while the app is open. Notes from the Action button wait until then, and so do their reminders.") }
                }
                if ModelFile.speech.isReady { LabeledContent("Speech recognition", value: "Whisper") }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done", systemImage: "checkmark") { dismiss() } } }
        }
    }
}

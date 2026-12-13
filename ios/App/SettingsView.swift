import SwiftUI

struct SettingsView: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Missing()
                if AppleModel.isReady { LabeledContent("Titles, tags and reminders", value: "Apple Intelligence") }
                if ModelFile.speech.isReady { LabeledContent("Speech recognition", value: "Whisper") }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done", systemImage: "checkmark") { dismiss() } } }
        }
    }
}

import SwiftUI

struct ReminderView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let item: Item
    @State private var date = Date.now.addingTimeInterval(3600)
    @State private var repeats = false
    @State private var every = 1
    @State private var unit = Repeat.Unit.day
    @State private var error: String?

    var body: some View {
        NavigationStack {
            Form {
                DatePicker("Date and time", selection: $date)
                Toggle("Repeat", isOn: $repeats)
                if repeats {
                    Stepper("Every \(every)", value: $every, in: 1...999)
                    Picker("Unit", selection: $unit) {
                        ForEach(Repeat.Unit.allCases, id: \.self) { Text($0.rawValue) }
                    }
                }
                if let error { Text(error).foregroundStyle(.red) }
                if item.reminder != nil {
                    Button("Remove reminder", role: .destructive) {
                        stack.removeReminder(of: item)
                        dismiss()
                    }
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save", systemImage: "checkmark", action: save) }
            }
        }
        .presentationDetents([.medium])
        .onAppear {
            guard let reminder = item.reminder else { return }
            // One that is over is no starting point.
            if reminder.nextAt != nil, let start = Stack.local.date(from: reminder.start) { date = start }
            if let r = reminder.repeat { (repeats, every, unit) = (true, r.every, r.unit) }
        }
    }

    private func save() {
        do {
            try stack.remind(item, at: date, repeating: repeats ? Repeat(every: every, unit: unit) : nil)
            dismiss()
        } catch {
            self.error = error.localizedDescription == "reminder_past" ? "This time has already passed." : error.localizedDescription
        }
    }
}

struct SettingsView: View {
    private let speech = ModelFile.speech
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Missing(all: true)
                if AppleModel.isReady { LabeledContent("Cards and reminders", value: "Apple Intelligence") }
                if speech.isReady { LabeledContent("Speech recognition", value: "Whisper") }
                if ModelFile.qwen.isReady { LabeledContent("Cards in Russian", value: "Qwen") }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done", systemImage: "checkmark") { dismiss() } } }
        }
    }
}

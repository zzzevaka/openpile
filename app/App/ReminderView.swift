import SwiftUI

struct ReminderView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let item: Item
    /// On the full minute: the picker does not show the seconds and keeps them.
    @State private var date = Calendar.current.dateInterval(of: .minute, for: .now.addingTimeInterval(3600))?.start ?? .now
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
                        ForEach(Repeat.Unit.allCases, id: \.self) { Text($0.label) }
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
            .formStyle(.grouped)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Save", systemImage: "checkmark", action: save) }
            }
        }
        #if os(macOS)
        .frame(width: 380, height: 320)
        #else
        .presentationDetents([.medium])
        #endif
        .onAppear {
            guard let reminder = item.reminder else { return }
            // One that is over is no starting point.
            if reminder.nextAt != nil, let start = LocalTime(reminder.start) { date = start.moment(in: .current) }
            if let r = reminder.repeat { (repeats, every, unit) = (true, r.every, r.unit) }
        }
    }

    private func save() {
        do {
            try stack.remind(item, at: date, repeating: repeats ? Repeat(every: every, unit: unit) : nil)
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private extension Repeat.Unit {
    var label: LocalizedStringKey {
        switch self {
        case .minute: "minutes"
        case .hour: "hours"
        case .day: "days"
        case .week: "weeks"
        case .month: "months"
        case .year: "years"
        }
    }
}

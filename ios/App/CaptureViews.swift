import SwiftUI

/// A new note, or the comment on a picture.
struct ComposeView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let picture: Data?
    @State private var text = ""
    @FocusState private var focused: Bool

    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            VStack(alignment: .leading) {
                TextField(picture == nil ? "What to remember?" : "Comment", text: $text, axis: .vertical)
                    .font(.title3)
                    .focused($focused)
                if let picture, let image = UIImage(data: picture) {
                    Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                }
                Spacer(minLength: 0)
            }
            .padding()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark") {
                        if let picture { stack.addPicture(picture, comment: words) } else { stack.addNote(words) }
                        dismiss()
                    }
                    .disabled(picture == nil && words.isEmpty)
                }
            }
        }
        .presentationDetents(picture == nil ? [.medium, .large] : [.large])
        .onAppear { focused = true }
    }
}

struct RecorderView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var recorder = Recorder()
    @State private var denied = false

    var body: some View {
        VStack(spacing: 28) {
            if denied {
                Text("No microphone access")
                Button("Open Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }
            } else {
                Text(Duration.seconds(recorder.seconds), format: .time(pattern: .minuteSecond)).font(.largeTitle.monospacedDigit())
                Capsule().fill(.red).frame(width: 40 + 200 * CGFloat(recorder.level), height: 6).animation(.linear(duration: 0.1), value: recorder.level)
                HStack(spacing: 40) {
                    Button("Cancel", systemImage: "xmark") { dismiss() }.buttonStyle(.bordered)
                    Button("Save", systemImage: "checkmark") {
                        if let file = recorder.stop(keep: true) { stack.addRecording(file) }
                        dismiss()
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(!recorder.isRecording)
                }
                .labelStyle(.iconOnly).buttonBorderShape(.circle).controlSize(.extraLarge)
            }
        }
        .padding()
        .presentationDetents([.height(260)])
        .interactiveDismissDisabled(recorder.isRecording)
        .task {
            do { denied = try await !recorder.start() } catch { stack.error = error.localizedDescription; dismiss() }
            while !Task.isCancelled, recorder.isRecording {
                recorder.update()
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
        .onDisappear { recorder.stop(keep: false) }
    }
}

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
    @Environment(SpeechModel.self) private var speech
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                LabeledContent("Cards", value: AppleModel.isReady ? "Apple Intelligence" : "Apple Intelligence is off")
                if speech.isReady {
                    LabeledContent("Speech recognition", value: "Whisper")
                } else if let progress = speech.progress {
                    ProgressView("Speech recognition", value: progress)
                } else {
                    Button("Download speech recognition (\(SpeechModel.size.formatted(.byteCount(style: .file))))") { speech.download() }
                }
                if let error = speech.error { Text(error).foregroundStyle(.red) }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done", systemImage: "checkmark") { dismiss() } } }
        }
    }
}

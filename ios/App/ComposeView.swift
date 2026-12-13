import PhotosUI
import SwiftUI

/// A new note: text, typed or dictated, and a picture if there is one.
struct ComposeView: View {
    @Environment(Stack.self) private var stack
    @Environment(SpeechModel.self) private var speech
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    /// What to begin with.
    let start: Launch

    @State private var text = ""
    @State private var picture: Data?
    @State private var picked: PhotosPickerItem?
    @State private var picking = false
    @State private var recorder = Recorder()
    @State private var noMicrophone = false
    @State private var transcribing = false
    @State private var recording: Task<Void, Never>?
    @FocusState private var focused: Bool

    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("What to remember?", text: $text, axis: .vertical).font(.title3).focused($focused)
                    if let picture, let image = UIImage(data: picture) {
                        Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                            .overlay(alignment: .topTrailing) {
                                Button("Remove picture", systemImage: "xmark.circle.fill") { self.picture = nil }
                                    .labelStyle(.iconOnly).font(.title2).padding(8)
                            }
                    }
                }
                .padding()
            }
            .safeAreaInset(edge: .bottom) { sources.padding() }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark", action: save)
                        .disabled(transcribing || (words.isEmpty && picture == nil && !recorder.isRecording))
                }
            }
        }
        .interactiveDismissDisabled(recorder.isRecording || !words.isEmpty || picture != nil)
        .photosPicker(isPresented: $picking, selection: $picked, matching: .images)
        .onChange(of: picked) {
            guard let picked else { return }
            self.picked = nil
            Task {
                picture = try? await picked.loadTransferable(type: Data.self)
                focused = true
            }
        }
        .onAppear {
            switch start {
            case .note: focused = true
            case .voice: record()
            case .picture: picking = true
            }
        }
        .onDisappear {
            recording?.cancel()
            recorder.stop(keep: false)
        }
    }

    @ViewBuilder private var sources: some View {
        if noMicrophone {
            Button("Allow the microphone in Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }
        } else if recorder.isRecording {
            HStack(spacing: 16) {
                Text(Duration.seconds(recorder.seconds), format: .time(pattern: .minuteSecond)).monospacedDigit()
                Capsule().fill(.red).frame(height: 6).scaleEffect(x: 0.1 + 0.9 * CGFloat(recorder.level), anchor: .leading)
                    .animation(.linear(duration: 0.1), value: recorder.level)
                Button("Stop", systemImage: "stop.fill") { Task { await insertRecording() } }
                    .labelStyle(.iconOnly).buttonStyle(.borderedProminent).buttonBorderShape(.circle).controlSize(.large).tint(.red)
            }
        } else if transcribing {
            ProgressView("Transcribing…").frame(maxWidth: .infinity)
        } else {
            HStack(spacing: 12) {
                Button("Dictate", systemImage: "mic") { record() }
                Button("Picture", systemImage: "photo") { picking = true }
                Spacer()
            }
            .buttonStyle(.bordered).buttonBorderShape(.capsule)
        }
    }

    private func record() {
        focused = false
        recording = Task {
            do { noMicrophone = try await !recorder.start() } catch { stack.error = error.localizedDescription }
            while !Task.isCancelled, recorder.isRecording {
                recorder.update()
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    /// Ends the dictation and adds its words to the text.
    private func insertRecording() async {
        guard let file = recorder.stop(keep: true) else { return }
        guard speech.isReady else {
            // Kept as it is, until there is something to recognize it with.
            stack.addRecording(file)
            return dismissIfEmpty()
        }
        transcribing = true
        defer { transcribing = false }
        do {
            let said = try await Speech.shared.transcribe(file)
            text = words.isEmpty ? said : words + " " + said
            try? FileManager.default.removeItem(at: file)
        } catch {
            stack.addRecording(file)
            dismissIfEmpty()
        }
    }

    private func dismissIfEmpty() {
        if words.isEmpty, picture == nil { dismiss() }
    }

    private func save() {
        // Nothing to wait for: the recording is the whole note.
        if recorder.isRecording, words.isEmpty, picture == nil {
            if let file = recorder.stop(keep: true) { stack.addRecording(file) }
            return dismiss()
        }
        Task {
            if recorder.isRecording { await insertRecording() }
            if !words.isEmpty || picture != nil { stack.addNote(words, picture: picture) }
            dismiss()
        }
    }
}

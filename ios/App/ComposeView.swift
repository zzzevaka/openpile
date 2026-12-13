import PhotosUI
import SwiftUI

/// A new note: text, typed or dictated, and pictures.
struct ComposeView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var text = ""
    @State private var pictures: [Picture] = []
    @State private var recordings: [Stack.NewFile] = []
    @State private var picked: [PhotosPickerItem] = []
    @State private var picking = false
    @State private var recorder = Recorder()
    @State private var noMicrophone = false
    @State private var transcribing = false
    @State private var recording: Task<Void, Never>?
    @FocusState private var focused: Bool

    private struct Picture: Identifiable {
        let id = UUID()
        let data: Data
        let image: UIImage
    }

    private var isEmpty: Bool { words.isEmpty && pictures.isEmpty }

    private var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("What to remember?", text: $text, axis: .vertical).font(.title3).focused($focused)
                    if !pictures.isEmpty { strip }
                    ForEach(recordings, id: \.url) { recording in
                        VoiceBubble(file: recording.url) {
                            recordings.removeAll { $0.url == recording.url }
                            try? FileManager.default.removeItem(at: recording.url)
                        }
                    }
                }
                .padding()
            }
            .safeAreaInset(edge: .bottom) { sources.frame(height: 52).padding() }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark", action: save)
                        .disabled(transcribing || (isEmpty && recordings.isEmpty && !recorder.isRecording))
                }
            }
        }
        .interactiveDismissDisabled(recorder.isRecording || !isEmpty)
        .photosPicker(isPresented: $picking, selection: $picked, matching: .images)
        .onChange(of: picked) {
            guard !picked.isEmpty else { return }
            let new = picked
            picked = []
            Task {
                pictures += await new.pictures().compactMap { data in UIImage(data: data).map { Picture(data: data, image: $0) } }
                focused = true
            }
        }
        .onAppear { focused = true }
        .onDisappear {
            recording?.cancel()
            recorder.stop(keep: false)
            for recording in recordings { try? FileManager.default.removeItem(at: recording.url) } // those of a saved note have moved
        }
    }

    private var strip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(pictures) { picture in
                    Image(uiImage: picture.image).resizable().scaledToFill().frame(width: 104, height: 104).clipShape(.rect(cornerRadius: 14))
                        .overlay(alignment: .topTrailing) {
                            Button("Remove picture", systemImage: "xmark.circle.fill") { withAnimation(.snappy) { pictures.removeAll { $0.id == picture.id } } }
                                .labelStyle(.iconOnly).font(.title3).foregroundStyle(.white, .black.opacity(0.55)).padding(5)
                        }
                }
            }
        }
        .scrollClipDisabled()
    }

    @ViewBuilder private var sources: some View {
        if noMicrophone {
            Button("Allow the microphone in Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }
        } else if recorder.isRecording {
            RecordingPill(recorder: recorder) { recorder.stop(keep: false) } save: { Task { await insertRecording() } }
        } else if transcribing {
            ProgressView("Transcribing…").frame(maxWidth: .infinity)
        } else {
            HStack(spacing: 12) {
                Button { record() } label: { icon("mic.fill") }.accessibilityLabel("Dictate")
                Button { picking = true } label: { icon("photo.on.rectangle") }.accessibilityLabel("Add pictures")
                Spacer()
            }
            .buttonStyle(.bordered).buttonBorderShape(.circle)
        }
    }

    /// The same size for both, whatever the symbol.
    private func icon(_ symbol: String) -> some View { Image(systemName: symbol).font(.title3).frame(width: 30, height: 34) }

    private func record() {
        recording = Task {
            do { noMicrophone = try await !recorder.start() } catch { stack.error = error.localizedDescription }
            while !Task.isCancelled, recorder.isRecording {
                recorder.update()
                try? await Task.sleep(for: .milliseconds(90))
            }
        }
    }

    /// Ends the dictation and adds its words to the text. The recording stays with the note.
    private func insertRecording() async {
        guard let file = recorder.stop(keep: true) else { return }
        transcribing = true
        defer { transcribing = false }
        let said = try? await Speech.shared.transcribe(file)
        if let said { text = words.isEmpty ? said : words + " " + said }
        // Without its words it is transcribed again as a part of the note.
        recordings.append(.init(kind: .audio, url: file, text: said))
    }

    private func save() {
        Task {
            if recorder.isRecording {
                if isEmpty, recordings.isEmpty, let file = recorder.stop(keep: true) {
                    // Nothing to wait for: the recording is the whole note.
                    recordings = [.init(kind: .audio, url: file)]
                } else {
                    await insertRecording()
                }
            }
            stack.addNote(words, pictures: pictures.map(\.data), recordings: recordings)
            dismiss()
        }
    }
}

/// The same as on the Mac (mac/src/Recorder.tsx): time, a live waveform, discard and save.
private struct RecordingPill: View {
    let recorder: Recorder
    let discard: () -> Void
    let save: () -> Void
    @State private var dimmed = false

    private static let red = Color(red: 1, green: 0.27, blue: 0.23)

    var body: some View {
        HStack(spacing: 10) {
            Circle().fill(Self.red).frame(width: 9, height: 9).opacity(dimmed ? 0.35 : 1)
                .animation(.easeInOut(duration: 0.7).repeatForever(autoreverses: true), value: dimmed)
            Text(Duration.seconds(recorder.seconds), format: .time(pattern: .minuteSecond))
                .font(.system(size: 16, weight: .semibold)).monospacedDigit().frame(minWidth: 40, alignment: .leading)
            waveform
            button("xmark", .white.opacity(0.12), "Discard recording", action: discard)
            button("checkmark", Self.red, "Finish recording", action: save)
        }
        .foregroundStyle(.white)
        .padding(.leading, 18).padding(.trailing, 8)
        .frame(height: 52)
        .background(Color(white: 0.11), in: .capsule)
        .onAppear { dimmed = true }
    }

    /// New bars come in on the right, those that do not fit leave on the left.
    private var waveform: some View {
        Color.clear.frame(height: 30).overlay(alignment: .trailing) {
            HStack(spacing: 2) {
                ForEach(recorder.wave.indices, id: \.self) { i in
                    // Speech peaks sit well below 1: a square root keeps quiet speech visible.
                    let height = 3 + CGFloat(recorder.wave[i].squareRoot()) * 25
                    Capsule().fill(.white.opacity(0.78)).frame(width: 3, height: height).animation(.linear(duration: 0.07), value: height)
                }
            }
            .fixedSize()
        }
        .clipped()
        .accessibilityHidden(true)
    }

    private func button(_ symbol: String, _ color: Color, _ label: LocalizedStringKey, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 14, weight: .bold)).frame(width: 36, height: 36).background(color, in: .circle)
        }
        .buttonStyle(.plain).accessibilityLabel(label)
    }
}

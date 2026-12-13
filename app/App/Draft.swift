import SwiftUI

/// A note that is being written: text, typed or dictated, pictures and recordings.
@MainActor @Observable
final class Draft {
    var text = ""
    private(set) var files: [Stack.NewFile] = []
    private(set) var transcribing = false
    private(set) var noMicrophone = false
    var error: String?
    let recorder = Recorder()
    @ObservationIgnored private let transcribe: (URL) async throws -> String
    @ObservationIgnored private var metering: Task<Void, Never>?
    /// Changes when the draft is thrown away: what is still under way then belongs to nothing.
    @ObservationIgnored private var generation = 0

    private static let longestRecording: TimeInterval = 15 * 60

    init(transcribe: @escaping (URL) async throws -> String = { try await Speech.shared.transcribe($0) }) {
        self.transcribe = transcribe
    }

    var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    var isEmpty: Bool { words.isEmpty && files.isEmpty && !recorder.isRecording && !transcribing }
    var pictures: [Stack.NewFile] { files.filter { $0.kind == .image } }
    var recordings: [Stack.NewFile] { files.filter { $0.kind == .audio } }

    func add(_ new: [Stack.NewFile]) { files += new }

    func remove(_ file: Stack.NewFile) {
        files.removeAll { $0.url == file.url }
        try? FileManager.default.removeItem(at: file.url)
    }

    /// `finished`: the recording has become too long and has been ended.
    func record(finished: @escaping () -> Void = {}) {
        guard !recorder.isRecording, metering == nil else { return }
        metering = Task {
            defer { metering = nil }
            do { noMicrophone = try await !recorder.start() } catch { self.error = error.localizedDescription }
            while !Task.isCancelled, recorder.isRecording {
                recorder.update()
                if recorder.seconds > Self.longestRecording {
                    finished()
                    return await finishRecording()
                }
                try? await Task.sleep(for: .milliseconds(90))
            }
        }
    }

    func discardRecording() {
        metering?.cancel()
        recorder.stop(keep: false)
    }

    /// Ends the dictation and adds its words to the text. The recording stays with the note.
    func finishRecording() async {
        guard let file = recorder.stop(keep: true) else { return }
        let mine = generation
        transcribing = true
        let said = try? await transcribe(file)
        guard mine == generation else { return (try? FileManager.default.removeItem(at: file)) ?? () }
        transcribing = false
        if let said { text = words.isEmpty ? said : words + " " + said }
        // Without its words it is transcribed again as a part of the note.
        files.append(.init(kind: .audio, url: file, text: said))
    }

    /// Ends a recording without waiting for its words: they follow when the note is there.
    func keepRecording() {
        metering?.cancel()
        if let file = recorder.stop(keep: true) { files.append(.init(kind: .audio, url: file)) }
    }

    func save(to stack: Stack) async {
        if recorder.isRecording {
            // Nothing to wait for if the recording is the whole note.
            if words.isEmpty, files.isEmpty { keepRecording() } else { await finishRecording() }
        }
        if !words.isEmpty || !files.isEmpty { stack.addNote(words, files: files) }
        clear()
    }

    func clear() {
        generation += 1
        discardRecording()
        for file in files { try? FileManager.default.removeItem(at: file.url) } // those of a saved note have moved
        (text, files, transcribing, noMicrophone, error) = ("", [], false, false, nil)
    }
}

/// What has been put into a draft beside its text.
struct DraftFiles: View {
    let draft: Draft

    var body: some View {
        if !draft.pictures.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(draft.pictures, id: \.url) { picture in
                        AlbumPicture(file: picture.url).frame(width: 104, height: 104).clipShape(.rect(cornerRadius: 14))
                            .overlay(alignment: .topTrailing) {
                                Button("Remove picture", systemImage: "xmark.circle.fill") { withAnimation(.snappy) { draft.remove(picture) } }
                                    .buttonStyle(.plain).labelStyle(.iconOnly).font(.title3).foregroundStyle(.white, .black.opacity(0.55)).padding(5)
                            }
                    }
                }
            }
            .scrollClipDisabled()
        }
        ForEach(draft.recordings, id: \.url) { recording in
            VoiceBubble(file: recording.url) { draft.remove(recording) }
        }
        if let error = draft.error { Text(error).foregroundStyle(.red) }
    }
}

/// Where more comes from: the microphone, pictures, and what the platform adds.
struct DraftSources<More: View>: View {
    let draft: Draft
    @ViewBuilder var more: More

    var body: some View {
        if draft.noMicrophone {
            Button("Allow the microphone in Settings") { openMicrophoneSettings() }
        } else if draft.recorder.isRecording {
            RecordingPill(recorder: draft.recorder, discard: draft.discardRecording) { Task { await draft.finishRecording() } }
        } else if draft.transcribing {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Transcribing…").foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity)
        } else {
            HStack(spacing: 12) {
                Button { draft.record() } label: { icon("mic.fill") }.accessibilityLabel("Dictate").help("Dictate")
                PicturePicker(add: draft.add) { icon("photo.on.rectangle") }.accessibilityLabel("Add pictures").help("Add pictures")
                more
            }
            .buttonStyle(.bordered).buttonBorderShape(.circle)
        }
    }

    private func icon(_ symbol: String) -> some View { SourceIcon(symbol: symbol) }
}

/// The same size for all, whatever the symbol.
struct SourceIcon: View {
    let symbol: String

    var body: some View {
        #if os(macOS)
        Image(systemName: symbol).frame(width: 20, height: 22)
        #else
        Image(systemName: symbol).font(.title3).frame(width: 30, height: 34)
        #endif
    }
}

/// Time, a live waveform, discard and save.
struct RecordingPill: View {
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
        .buttonStyle(.plain).accessibilityLabel(label).help(label)
    }
}

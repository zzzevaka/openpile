import SwiftUI

/// A note that is being written: text, typed or dictated, pictures and recordings.
@MainActor @Observable
final class Draft {
    var text = ""
    /// Where the note goes.
    var place = Place.stack
    private(set) var files: [Stack.NewFile] = []
    private(set) var transcribing = false
    private(set) var noMicrophone = false
    var error: String?
    let recorder = Recorder()
    /// What is being said, while a recording runs.
    private(set) var live: LiveTranscript?
    @ObservationIgnored private var metering: Task<Void, Never>?
    @ObservationIgnored private var following: Task<Void, any Error>?
    /// Changes when the draft is thrown away: what is still under way then belongs to nothing.
    @ObservationIgnored private var generation = 0

    private static let longestRecording: TimeInterval = 15 * 60

    var words: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    var isEmpty: Bool { words.isEmpty && files.isEmpty && !recorder.isRecording && !transcribing }
    var pictures: [Stack.NewFile] { files.filter { $0.kind == .image } }
    var recordings: [Stack.NewFile] { files.filter { $0.kind == .audio } }

    func add(_ new: [Stack.NewFile]) { files += new }

    func remove(_ file: Stack.NewFile) {
        files.removeAll { $0.url == file.url }
        try? FileManager.default.removeItem(at: file.url)
    }

    func record() {
        guard !recorder.isRecording, metering == nil, !transcribing else { return }
        metering = Task {
            defer { metering = nil }
            do { noMicrophone = try await !recorder.start() } catch { self.error = error.localizedDescription }
            guard recorder.isRecording else { return }
            follow()
            while !Task.isCancelled, recorder.isRecording {
                recorder.update()
                if recorder.seconds > Self.longestRecording { return await finishRecording() }
                try? await Task.sleep(for: .milliseconds(90))
            }
        }
    }

    /// The phrases come into the text while the recording goes on.
    private func follow() {
        guard let microphone = recorder.microphone else { return }
        let live = LiveTranscript { try await Speech.shared.transcribe($0, language: $1, before: $2, quick: $3) } add: { [unowned self] phrase in append(phrase) }
        self.live = live
        following = Task {
            await Speech.shared.hold()
            try await live.follow(microphone.samples) { !Task.isCancelled && recorder.isRecording }
        }
    }

    private func append(_ phrase: String) {
        let space = text.isEmpty || text.last?.isWhitespace == true ? "" : " "
        text += space + phrase
    }

    private func stopFollowing() {
        guard live != nil else { return }
        Task { [following] in
            _ = try? await following?.value // which has taken hold of the model
            await Speech.shared.release()
        }
        (live, following) = (nil, nil)
    }

    /// Throws away the recording and what has come into the text from it, unless that was edited.
    func discardRecording() {
        metering?.cancel()
        following?.cancel()
        recorder.stop(keep: false)
        if let said = live?.text, !said.isEmpty, text.hasSuffix(said) {
            text = String(text.dropLast(said.count)).trimmingCharacters(in: .whitespaces)
        }
        stopFollowing()
    }

    /// Ends the dictation; only the last phrase is still to come. The recording stays with the note.
    func finishRecording() async {
        guard let file = recorder.stop(keep: true), let live, let microphone = recorder.microphone else { return }
        let mine = generation
        transcribing = true
        var said: String?
        do {
            try await following?.value
            try await live.finish(from: microphone.samples)
            said = live.text
        } catch { print("dictation: \(error)") }
        guard mine == generation else {
            try? FileManager.default.removeItem(at: file)
            return
        }
        transcribing = false
        stopFollowing()
        // Without its words it is transcribed again as a part of the note; those that have come are part of it already.
        if said == nil, !live.text.isEmpty { said = live.text }
        files.append(.init(kind: .audio, url: file, text: said))
    }

    /// Ends a recording without waiting for its words: they follow when the note is there.
    func keepRecording() {
        metering?.cancel()
        following?.cancel()
        // Nil if nothing has come into the text: then the note gets the words of the whole recording.
        let said = live.flatMap { $0.text.isEmpty ? nil : $0.text }
        if let file = recorder.stop(keep: true) { files.append(.init(kind: .audio, url: file, text: said)) }
        stopFollowing()
    }

    /// False if it could not be saved: then all of it is still here.
    func save(to stack: Stack) async -> Bool {
        if recorder.isRecording {
            // Nothing to wait for if the recording is the whole note.
            if words.isEmpty, files.isEmpty, live?.tentative.isEmpty != false { keepRecording() } else { await finishRecording() }
        }
        do {
            if !words.isEmpty || !files.isEmpty { try stack.add(text: words, files: files, in: place) }
        } catch {
            self.error = error.localizedDescription
            return false
        }
        clear()
        return true
    }

    func clear() {
        generation += 1
        discardRecording()
        for file in files { try? FileManager.default.removeItem(at: file.url) } // those of a saved note have moved
        place = .stack
        (text, files, transcribing, noMicrophone, error) = ("", [], false, false, nil)
    }
}

/// What has been put into a draft beside its text.
struct DraftFiles: View {
    let draft: Draft

    var body: some View {
        // What may still change.
        if let live = draft.live, !live.tentative.isEmpty { Text(live.tentative).foregroundStyle(.secondary) }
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

/// Where the note goes, to choose another folder. Not there without folders; locked ones only while they are open.
struct DraftPlace: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    @Bindable var draft: Draft

    var body: some View {
        if !stack.folders.isEmpty {
            Menu(stack.name(of: draft.place), systemImage: draft.place.symbol) {
                Picker("Folder", selection: $draft.place) {
                    ForEach(stack.places.filter { $0 != .archive && !(lock.isLocked && stack.isLocked($0)) || $0 == draft.place }, id: \.self) {
                        Label(stack.name(of: $0), systemImage: stack.isLocked($0) ? "lock" : $0.symbol).tag($0)
                    }
                }
                .pickerStyle(.inline).labelsHidden()
            }
            .labelStyle(.titleAndIcon)
            .font(.subheadline).foregroundStyle(.secondary).buttonStyle(.plain).fixedSize()
        }
    }
}

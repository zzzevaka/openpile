import AVFoundation
import SwiftUI

/// The attachments of a note as in a messenger: pictures as an album, recordings as voice messages,
/// the original text as a quote.
struct Attachments: View {
    @Environment(Stack.self) private var stack
    let item: Item
    @State private var open: Opened?

    private struct Opened: Identifiable { let id: String }

    private var pictures: [Attachment] { item.attachments.filter { $0.kind == .image } }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !pictures.isEmpty {
                Album(files: pictures.compactMap(stack.url)) { i in
                    Button { open = Opened(id: pictures[i].id) } label: { AlbumPicture(file: stack.url(of: pictures[i])) }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Picture \(i + 1)")
                        .contextMenu {
                            if let text = pictures[i].text, !text.isEmpty {
                                Button("Copy text", systemImage: "doc.on.doc") { Pasteboard.copy(text) }
                            }
                            Button("Delete picture", systemImage: "trash", role: .destructive) { stack.remove(pictures[i]) }
                        }
                }
            }
            ForEach(item.attachments.filter { $0.kind == .audio }) { recording in
                if let file = stack.url(of: recording) {
                    VoiceBubble(file: file) { stack.remove(recording) }
                }
            }
            ForEach(item.attachments.filter { $0.kind == .original }) { Quote(text: $0.text ?? "") }
        }
        #if os(macOS)
        .sheet(item: $open) { Viewer(item: item, shown: $0.id) }
        #else
        .fullScreenCover(item: $open) { Viewer(item: item, shown: $0.id) }
        #endif
    }
}

/// Rows of one to three pictures in one rounded frame. A single picture keeps its proportions.
struct Album<Cell: View>: View {
    let files: [URL]
    @ViewBuilder let cell: (Int) -> Cell

    var body: some View {
        Group {
            if files.count == 1 {
                cell(0).aspectRatio(min(max(Pictures.proportions(of: files[0]) ?? 1, 0.7), 3), contentMode: .fit).frame(maxHeight: 420)
            } else {
                VStack(spacing: 3) {
                    ForEach(Self.rows(files.count), id: \.self) { row in
                        HStack(spacing: 3) {
                            ForEach(row, id: \.self) { i in cell(i).frame(maxWidth: .infinity) }
                        }
                        .frame(height: row.count == 1 ? 220 : row.count == 2 ? 170 : 116)
                    }
                }
            }
        }
        .clipShape(.rect(cornerRadius: 18))
        // A dark screenshot would have no edge on a dark window.
        .overlay { RoundedRectangle(cornerRadius: 18).strokeBorder(.primary.opacity(0.12)).allowsHitTesting(false) }
    }

    /// 2: [2], 3: [1, 2], 4: [2, 2], 5: [2, 3], 6: [3, 3], 7: [2, 2, 3] …
    static func rows(_ count: Int) -> [Range<Int>] {
        var sizes = count == 3 ? [1, 2] : [Int](repeating: 3, count: count / 3)
        if count != 3 {
            switch count % 3 {
            case 1: sizes = (count == 1 ? [1] : [2, 2]) + sizes.dropFirst()
            case 2: sizes.insert(2, at: 0)
            default: break
            }
        }
        var start = 0
        return sizes.map { size in
            defer { start += size }
            return start..<start + size
        }
    }
}

/// Fills the place that the album gives it.
struct AlbumPicture: View {
    let file: URL?
    @State private var image: CGImage?

    init(file: URL?) {
        self.file = file
        _image = State(initialValue: Pictures.loaded(file, pixels: 1200))
    }

    var body: some View {
        Color.secondary.opacity(0.15)
            .overlay { if let image { Image(decorative: image, scale: 1).resizable().scaledToFill() } }
            .clipped()
            .contentShape(.rect)
            .task(id: file) { image = if let file { await Pictures.load(file, pixels: 1200) } else { nil } }
    }
}

/// A voice message: play and the waveform to seek in. What was said is the note's text or its original text.
struct VoiceBubble: View {
    let file: URL
    var delete: (() -> Void)?
    @State private var player: AVAudioPlayer?
    @State private var playing = false
    /// Seconds.
    @State private var time = 0.0
    @State private var wave = [Float](repeating: 0, count: Self.bars)

    private nonisolated static let bars = 44

    var body: some View {
        HStack(spacing: 12) {
            Button { toggle() } label: {
                Image(systemName: playing ? "pause.fill" : "play.fill").foregroundStyle(.white)
                    .frame(width: 42, height: 42).background(Color.accentColor, in: .circle)
            }
            .accessibilityLabel(playing ? "Pause" : "Play")
            waveform
            // The time that has passed, or the length.
            Text(Duration.seconds(time > 0 ? time : player?.duration ?? 0), format: .time(pattern: .minuteSecond))
                .font(.caption).monospacedDigit().foregroundStyle(.secondary)
        }
        .buttonStyle(.borderless)
        .padding(10)
        .background(Color.secondary.opacity(0.1), in: .rect(cornerRadius: 18))
        #if os(iOS)
        .contentShape(.contextMenuPreview, .rect(cornerRadius: 18))
        #endif
        .contextMenu {
            ShareLink(item: file)
            if let delete { Button("Delete recording", systemImage: "trash", role: .destructive, action: delete) }
        }
        .task(id: file) {
            player = try? AVAudioPlayer(contentsOf: file)
            let file = file
            wave = await Task.detached { Self.wave(of: file) }.value
        }
        .task(id: playing) {
            while playing, !Task.isCancelled {
                // At the end the player goes back to the start by itself.
                (playing, time) = (player?.isPlaying == true, player?.currentTime ?? 0)
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
        .onDisappear {
            player?.stop()
            playing = false
        }
    }

    private var position: Double { time / max(player?.duration ?? 0, 0.1) }

    private var waveform: some View {
        GeometryReader { space in
            HStack(spacing: 2) {
                ForEach(wave.indices, id: \.self) { i in
                    Capsule()
                        .fill(Double(i) < position * Double(wave.count) ? Color.accentColor : Color.secondary.opacity(0.4))
                        .frame(height: 3 + CGFloat(wave[i]) * 25)
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(height: space.size.height)
            .contentShape(.rect)
            .gesture(DragGesture(minimumDistance: 8).onChanged { seek($0.location.x / space.size.width) })
            .onTapGesture { seek($0.x / space.size.width) }
        }
        .frame(height: 30)
        .accessibilityElement()
        .accessibilityLabel("Position")
        .accessibilityValue(position.formatted(.percent.precision(.fractionLength(0))))
        .accessibilityAdjustableAction { seek(position + ($0 == .increment ? 0.1 : -0.1)) }
    }

    private func seek(_ to: Double) {
        guard let player else { return }
        player.currentTime = min(max(to, 0), 0.999) * player.duration
        time = player.currentTime
    }

    private func toggle() {
        guard let player else { return }
        if player.isPlaying {
            player.pause()
            playing = false
            return
        }
        #if os(iOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        #endif
        playing = player.play()
    }

    /// The loudest moment of each part, the loudest of all is 1.
    nonisolated static func wave(of file: URL) -> [Float] {
        let silence = [Float](repeating: 0, count: bars)
        guard let audio = try? AVAudioFile(forReading: file), audio.length > 0,
              let buffer = AVAudioPCMBuffer(pcmFormat: audio.processingFormat, frameCapacity: AVAudioFrameCount(audio.length / Int64(bars)) + 1)
        else { return silence }
        let peaks = silence.map { _ -> Float in
            guard (try? audio.read(into: buffer)) != nil, let samples = buffer.floatChannelData?[0] else { return 0 }
            return UnsafeBufferPointer(start: samples, count: Int(buffer.frameLength)).reduce(0) { max($0, abs($1)) }
        }
        let loudest = max(peaks.max() ?? 0, 0.02) // noise alone stays low
        return peaks.map { ($0 / loudest).squareRoot() }
    }
}

/// What the user wrote or said before the model changed it.
private struct Quote: View {
    let text: String
    @State private var whole = false

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text("Original text").font(.caption.weight(.semibold)).foregroundStyle(Color.accentColor)
            Text(text).font(.subheadline).foregroundStyle(.secondary).lineLimit(whole ? nil : 3)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, 13)
        .overlay(alignment: .leading) { Capsule().fill(Color.accentColor).frame(width: 3) }
        .padding(12)
        .background(Color.accentColor.opacity(0.08), in: .rect(cornerRadius: 18))
        .contentShape(.rect)
        .onTapGesture { withAnimation(.snappy) { whole.toggle() } }
        .contextMenu { Button("Copy text", systemImage: "doc.on.doc") { Pasteboard.copy(text) } }
        .accessibilityAddTraits(.isButton)
    }
}

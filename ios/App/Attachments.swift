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
                                Button("Copy text", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
                            }
                            Button("Delete picture", systemImage: "trash", role: .destructive) { stack.remove(pictures[i]) }
                        }
                }
            }
            ForEach(item.attachments.filter { $0.kind == .audio }) { recording in
                if let file = stack.url(of: recording) {
                    // Not repeated if it is all that the note says.
                    VoiceBubble(file: file, text: recording.text == item.text ? nil : recording.text) { stack.remove(recording) }
                }
            }
            ForEach(item.attachments.filter { $0.kind == .original }) { Quote(text: $0.text ?? "") }
        }
        .fullScreenCover(item: $open) { Viewer(item: item, shown: $0.id) }
    }
}

/// Rows of one to three pictures in one rounded frame. A single picture keeps its proportions.
struct Album<Cell: View>: View {
    let files: [URL]
    @ViewBuilder let cell: (Int) -> Cell

    var body: some View {
        Group {
            if files.count == 1 {
                cell(0).aspectRatio(Self.proportions(of: files[0]), contentMode: .fit).frame(maxHeight: 420)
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

    /// Width to height, from the header of the file; very long pictures are cut.
    static func proportions(of file: URL) -> CGFloat {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let p = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = p[kCGImagePropertyPixelWidth] as? CGFloat, let height = p[kCGImagePropertyPixelHeight] as? CGFloat, width > 0, height > 0
        else { return 1 }
        let turned = (p[kCGImagePropertyOrientation] as? UInt32 ?? 1) > 4
        return min(max(turned ? height / width : width / height, 0.7), 3)
    }
}

/// Fills the place that the album gives it.
struct AlbumPicture: View {
    let file: URL?
    @State private var image: UIImage?

    var body: some View {
        Color(.secondarySystemFill)
            .overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } }
            .clipped()
            .contentShape(.rect)
            .task(id: file) { image = await file.asyncThumbnail(1200) }
    }
}

private extension Optional<URL> {
    /// Decoded off the main thread, and no larger than needed.
    func asyncThumbnail(_ pixels: Int) async -> UIImage? {
        guard let file = self else { return nil }
        return await Task.detached {
            guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
                  let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                      kCGImageSourceCreateThumbnailFromImageAlways: true,
                      kCGImageSourceCreateThumbnailWithTransform: true,
                      kCGImageSourceThumbnailMaxPixelSize: pixels,
                  ] as CFDictionary)
            else { return nil }
            return UIImage(cgImage: image)
        }.value
    }
}

/// The pictures of a note on the whole screen: swipe between them, pinch or tap twice to zoom.
private struct Viewer: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let item: Item
    @State var shown: String
    @State private var reading = false

    /// Not `item`'s, which are those of when it was opened.
    private var pictures: [Attachment] { (stack.item(item.id)?.attachments ?? []).filter { $0.kind == .image } }

    var body: some View {
        let pictures = pictures
        let current = pictures.first { $0.id == shown }
        NavigationStack {
            TabView(selection: $shown) {
                ForEach(pictures) { ZoomablePicture(file: stack.url(of: $0)).ignoresSafeArea().tag($0.id) }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea()
            .background(.black)
            .navigationTitle(pictures.count > 1 ? "\((pictures.firstIndex { $0.id == shown } ?? 0) + 1) of \(pictures.count)" : "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } }
                if let current {
                    ToolbarItemGroup(placement: .bottomBar) {
                        if let url = stack.url(of: current) { ShareLink(item: url) }
                        Spacer()
                        if let text = current.text, !text.isEmpty {
                            Button("Text from the picture", systemImage: "text.viewfinder") { reading = true }
                            Spacer()
                        }
                        Button("Delete picture", systemImage: "trash", role: .destructive) { delete(current) }
                    }
                }
            }
        }
        .environment(\.colorScheme, .dark)
        .sheet(isPresented: $reading) {
            ScrollView {
                Text(current?.text ?? "").textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(24)
            }
            .presentationDetents([.medium, .large])
        }
    }

    private func delete(_ picture: Attachment) {
        let all = pictures
        guard let i = all.firstIndex(of: picture) else { return }
        if all.count == 1 { dismiss() } else { shown = all[i == all.count - 1 ? i - 1 : i + 1].id }
        stack.remove(picture)
    }
}

/// SwiftUI has no scroll view that zooms.
private struct ZoomablePicture: UIViewRepresentable {
    let file: URL?

    func makeUIView(context: Context) -> ZoomView {
        let view = ZoomView()
        Task { view.picture.image = await file.asyncThumbnail(4000) }
        return view
    }

    func updateUIView(_: ZoomView, context: Context) {}

    final class ZoomView: UIScrollView, UIScrollViewDelegate {
        let picture = UIImageView()
        private var laidOut = CGSize.zero

        init() {
            super.init(frame: .zero)
            delegate = self
            maximumZoomScale = 6
            showsHorizontalScrollIndicator = false
            showsVerticalScrollIndicator = false
            contentInsetAdjustmentBehavior = .never
            picture.contentMode = .scaleAspectFit
            addSubview(picture)
            let twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
            twice.numberOfTapsRequired = 2
            addGestureRecognizer(twice)
        }

        required init?(coder: NSCoder) { nil }

        override func layoutSubviews() {
            super.layoutSubviews()
            guard bounds.size != laidOut else { return }
            laidOut = bounds.size
            zoomScale = 1
            picture.frame = CGRect(origin: .zero, size: bounds.size)
            contentSize = bounds.size
        }

        func viewForZooming(in _: UIScrollView) -> UIView? { picture }

        @objc private func tappedTwice(_ tap: UITapGestureRecognizer) {
            guard zoomScale == 1 else { return setZoomScale(1, animated: true) }
            let at = tap.location(in: picture)
            let size = CGSize(width: bounds.width / 3, height: bounds.height / 3)
            zoom(to: CGRect(origin: CGPoint(x: at.x - size.width / 2, y: at.y - size.height / 2), size: size), animated: true)
        }
    }
}

/// A voice message: play, the waveform to seek in, and what was said.
struct VoiceBubble: View {
    let file: URL
    var text: String?
    var delete: (() -> Void)?
    @State private var player: AVAudioPlayer?
    @State private var wave = [Float](repeating: 0, count: Self.bars)
    @State private var reading = false

    private nonisolated static let bars = 44

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                let playing = player?.isPlaying == true
                HStack(spacing: 12) {
                    Button { toggle() } label: {
                        Image(systemName: playing ? "pause.fill" : "play.fill").foregroundStyle(.white)
                            .frame(width: 42, height: 42).background(Color.accentColor, in: .circle)
                    }
                    .accessibilityLabel(playing ? "Pause" : "Play")
                    waveform(at: position)
                    // The time that has passed, or the length.
                    Text(Duration.seconds(position > 0 ? player?.currentTime ?? 0 : player?.duration ?? 0), format: .time(pattern: .minuteSecond))
                        .font(.caption).monospacedDigit().foregroundStyle(.secondary)
                    if text?.isEmpty == false {
                        Button { withAnimation(.snappy) { reading.toggle() } } label: {
                            Image(systemName: reading ? "chevron.up" : "text.quote").font(.footnote.weight(.semibold))
                                .frame(width: 30, height: 30).background(Color.accentColor.opacity(0.15), in: .circle)
                        }
                        .accessibilityLabel(reading ? "Hide what was said" : "What was said")
                    }
                }
                .buttonStyle(.borderless)
            }
            if reading, let text { Text(text).font(.subheadline).textSelection(.enabled) }
        }
        .padding(10)
        .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 18))
        .contentShape(.contextMenuPreview, .rect(cornerRadius: 18))
        .contextMenu {
            if let text, !text.isEmpty { Button("Copy text", systemImage: "doc.on.doc") { UIPasteboard.general.string = text } }
            ShareLink(item: file)
            if let delete { Button("Delete recording", systemImage: "trash", role: .destructive, action: delete) }
        }
        .task(id: file) {
            player = try? AVAudioPlayer(contentsOf: file)
            let file = file
            wave = await Task.detached { Self.wave(of: file) }.value
        }
        .onDisappear { player?.stop() }
    }

    private var position: Double { player.map { $0.currentTime / max($0.duration, 0.1) } ?? 0 }

    /// `position` is an argument so that SwiftUI sees it change.
    private func waveform(at position: Double) -> some View {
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
    }

    private func toggle() {
        guard let player else { return }
        if player.isPlaying { return player.pause() }
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        player.play()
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

/// What the user wrote before the model changed it.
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
        .contextMenu { Button("Copy text", systemImage: "doc.on.doc") { UIPasteboard.general.string = text } }
        .accessibilityAddTraits(.isButton)
    }
}

import AVFoundation

/// Records the microphone to a file and gives out what has been recorded so far, as 16 kHz mono.
final class Microphone: @unchecked Sendable {
    let file: URL
    private let engine = AVAudioEngine()
    /// Starting and stopping, one after the other.
    private let control = DispatchQueue(label: "microphone")
    /// For what follows.
    private let lock = NSLock()
    private var output: AVAudioFile?
    private var samples: [Float] = []
    private var peak: Float = 0
    private var changes: NSObjectProtocol?

    private static let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: Double(Speech.rate), channels: 1, interleaved: false)!

    /// Not on the main thread: the microphone can take a while to open.
    init() throws {
        file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).wav")
        output = try AVAudioFile(forWriting: file, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: Speech.rate,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
        ], commonFormat: .pcmFormatFloat32, interleaved: false)
        try control.sync { try listen() }
        // Other headphones, for example: the engine has stopped and the format may be another one.
        changes = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { [weak self] _ in
            self?.control.async { try? self?.listen() }
        }
    }

    private func listen() throws {
        let missing = CoreError(message: String(localized: "The recording did not start. Is there a microphone?"))
        let input = engine.inputNode
        input.removeTap(onBus: 0)
        if lock.withLock({ output == nil }) { return } // stopped meanwhile
        let from = input.outputFormat(forBus: 0)
        guard from.sampleRate > 0, from.channelCount > 0, let converter = AVAudioConverter(from: from, to: Self.format) else { throw missing }
        input.installTap(onBus: 0, bufferSize: 4096, format: from) { [weak self] buffer, _ in self?.take(buffer, converter) }
        engine.prepare()
        do { try engine.start() } catch { throw missing }
    }

    private func take(_ buffer: AVAudioPCMBuffer, _ converter: AVAudioConverter) {
        let room = AVAudioFrameCount(Double(buffer.frameLength) * Self.format.sampleRate / buffer.format.sampleRate) + 64
        guard let converted = AVAudioPCMBuffer(pcmFormat: Self.format, frameCapacity: room) else { return }
        var given = false
        converter.convert(to: converted, error: nil) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            given = true
            return buffer
        }
        guard converted.frameLength > 0, let data = converted.floatChannelData?[0] else { return }
        let new = UnsafeBufferPointer(start: data, count: Int(converted.frameLength))
        lock.withLock {
            guard let output else { return }
            try? output.write(from: converted)
            samples.append(contentsOf: new)
            peak = new.reduce(peak) { max($0, abs($1)) }
        }
    }

    /// What has been recorded from an index on.
    func samples(from: Int) -> [Float] { lock.withLock { from < samples.count ? Array(samples[from...]) : [] } }

    var seconds: TimeInterval { lock.withLock { Double(samples.count) / Double(Speech.rate) } }

    /// The loudest moment since the last call, 0 to 1.
    func takePeak() -> Float {
        lock.withLock {
            defer { peak = 0 }
            return min(peak, 1)
        }
    }

    func stop() {
        if let changes { NotificationCenter.default.removeObserver(changes) }
        changes = nil
        control.sync {
            lock.withLock { output = nil } // closes the file
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
        }
    }
}

import AVFoundation
import PosWhisper

/// Speech recognition with whisper.cpp. The model is in memory only while somebody needs it.
actor Speech {
    static let shared = Speech()
    private var whisper: OpaquePointer?
    private var users = 0

    /// Samples in a second, mono.
    nonisolated static let rate = 16_000

    /// Loads the model, which takes a moment, and keeps it until `release`.
    func hold() {
        users += 1
        _ = try? model()
    }

    func release() {
        users -= 1
        unload()
    }

    /// Unless somebody holds it.
    func unload() {
        guard users == 0 else { return }
        pos_whisper_close(whisper)
        whisper = nil
    }

    private func model() throws -> OpaquePointer {
        if let whisper { return whisper }
        // Put there by scripts/speech-model.sh.
        guard let model = Bundle.main.url(forResource: "ggml-large-v3-turbo-q5_0", withExtension: "bin") else {
            throw CoreError(message: "The speech model is not part of this build")
        }
        guard let opened = pos_whisper_open(model.path(percentEncoded: false)) else { throw CoreError(message: "speech recognition failed") }
        whisper = opened
        return opened
    }

    /// A whole recording.
    func transcribe(_ recording: URL) throws -> String {
        let samples = try Self.samples(of: recording)
        // Whisper makes up words for silence, and without samples repeats those of the last recording.
        return Phrase.hasSpeech(samples) ? try transcribe(samples).text : ""
    }

    /// `language`: "en", or nil to detect it. `before`: what was said just before.
    /// `quick`: for text that is only shown for a moment.
    func transcribe(_ samples: [Float], language: String? = nil, before: String = "", quick: Bool = false) throws -> (text: String, language: String) {
        let whisper = try model()
        guard let text = pos_whisper_transcribe(whisper, samples, Int32(samples.count), language, before.isEmpty ? nil : before, quick) else {
            throw CoreError(message: "speech recognition failed")
        }
        defer { free(text) }
        return (String(cString: text).trimmingCharacters(in: .whitespacesAndNewlines), String(cString: pos_whisper_language(whisper)))
    }

    /// Of a file that `Recorder` wrote.
    static func samples(of recording: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: recording)
        guard file.length > 0, let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length))
        else { return [] }
        try file.read(into: buffer)
        return Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
    }
}

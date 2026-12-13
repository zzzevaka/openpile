import AVFoundation
import PosWhisper

/// Speech recognition with whisper.cpp. The model is in memory only while there is work.
actor Speech {
    static let shared = Speech()
    private var whisper: OpaquePointer?

    func transcribe(_ recording: URL) async throws -> String {
        // Both models at once do not fit into the memory of a phone.
        await Qwen.shared.unload()
        guard let model = ModelFile.speechFile else { throw MissingModel(Processor.speechMissing) }
        let samples = try Self.samples(of: recording)
        if whisper == nil { whisper = pos_whisper_open(model.path(percentEncoded: false)) }
        guard let whisper, let text = pos_whisper_transcribe(whisper, samples, Int32(samples.count)) else {
            throw CoreError(message: "speech recognition failed")
        }
        defer { free(text) }
        return String(cString: text).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func unload() {
        pos_whisper_close(whisper)
        whisper = nil
    }

    /// 16 kHz mono, which is what `Recorder` writes.
    private static func samples(of recording: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: recording)
        guard file.length > 0, let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length))
        else { return [] }
        try file.read(into: buffer)
        return Array(UnsafeBufferPointer(start: buffer.floatChannelData![0], count: Int(buffer.frameLength)))
    }
}

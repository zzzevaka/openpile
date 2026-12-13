import AVFoundation

@MainActor @Observable
final class Recorder {
    private(set) var isRecording = false
    /// The loudest moments lately, 0 to 1, the newest last.
    private(set) var wave = Recorder.silence
    private static let silence = [Float](repeating: 0, count: 48)
    private(set) var seconds: TimeInterval = 0
    @ObservationIgnored private var recorder: AVAudioRecorder?
    #if os(macOS)
    private let playback = Playback()
    #endif

    /// False if there is no access to the microphone.
    func start() async throws -> Bool {
        guard await AVAudioApplication.requestRecordPermission() else { return false }
        #if os(macOS)
        await playback.pause()
        #endif
        let recorder: AVAudioRecorder
        do {
            // Off the main thread: the microphone can take a while to open.
            recorder = try await Task.detached { try Self.record() }.value.recorder
        } catch {
            goOn()
            throw error
        }
        guard !Task.isCancelled else { // closed meanwhile
            recorder.stop()
            recorder.deleteRecording()
            goOn()
            return true
        }
        self.recorder = recorder
        (wave, seconds) = (Self.silence, 0)
        isRecording = true
        return true
    }

    private struct Started: @unchecked Sendable { let recorder: AVAudioRecorder }

    nonisolated private static func record() throws -> Started {
        #if os(iOS)
        let session = AVAudioSession.sharedInstance()
        // Stops what is playing; `goOn` lets it go on.
        try session.setCategory(.record)
        try session.setActive(true)
        #endif
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).wav")
        let recorder = try AVAudioRecorder(url: file, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 16_000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
        ])
        recorder.isMeteringEnabled = true
        guard recorder.record() else { throw CoreError(message: String(localized: "The recording did not start. Is there a microphone?")) }
        return Started(recorder: recorder)
    }

    func update() {
        guard let recorder else { return }
        recorder.updateMeters()
        // From decibels to the share of the full scale, as the Mac app has it.
        wave = wave.dropFirst() + [min(1, pow(10, recorder.peakPower(forChannel: 0) / 20))]
        seconds = recorder.currentTime
    }

    /// What was playing before goes on.
    private func goOn() {
        #if os(macOS)
        Task { await playback.resume() }
        #else
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    /// The recording, or nil if it is not wanted.
    @discardableResult
    func stop(keep: Bool) -> URL? {
        guard let recorder else { return nil }
        recorder.stop()
        self.recorder = nil
        isRecording = false
        goOn()
        if !keep { recorder.deleteRecording() }
        return keep ? recorder.url : nil
    }
}

import AVFoundation

@MainActor @Observable
final class Recorder {
    private(set) var isRecording = false
    private(set) var level: Float = 0
    private(set) var seconds: TimeInterval = 0
    @ObservationIgnored private var recorder: AVAudioRecorder?

    /// False if there is no access to the microphone.
    func start() async throws -> Bool {
        guard await AVAudioApplication.requestRecordPermission() else { return false }
        // Off the main thread: the microphone can take a while to open.
        let recorder = try await Task.detached { try Self.record() }.value.recorder
        guard !Task.isCancelled else { // closed meanwhile
            recorder.stop()
            recorder.deleteRecording()
            return true
        }
        self.recorder = recorder
        isRecording = true
        return true
    }

    private struct Started: @unchecked Sendable { let recorder: AVAudioRecorder }

    nonisolated private static func record() throws -> Started {
        let session = AVAudioSession.sharedInstance()
        // Stops what is playing; `stop` lets it go on.
        try session.setCategory(.record)
        try session.setActive(true)
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).wav")
        let recorder = try AVAudioRecorder(url: file, settings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 16_000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
        ])
        recorder.isMeteringEnabled = true
        guard recorder.record() else { throw CoreError(message: "The recording did not start") }
        return Started(recorder: recorder)
    }

    func update() {
        guard let recorder else { return }
        recorder.updateMeters()
        level = max(0, 1 + recorder.averagePower(forChannel: 0) / 50)
        seconds = recorder.currentTime
    }

    /// The recording, or nil if it is not wanted.
    @discardableResult
    func stop(keep: Bool) -> URL? {
        guard let recorder else { return nil }
        recorder.stop()
        self.recorder = nil
        isRecording = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        if !keep { recorder.deleteRecording() }
        return keep ? recorder.url : nil
    }
}

import AVFoundation
#if os(iOS)
import UIKit
#endif

@MainActor @Observable
final class Recorder {
    private(set) var isRecording = false
    /// The loudest moments lately, 0 to 1, the newest last.
    private(set) var wave = Recorder.silence
    private static let silence = [Float](repeating: 0, count: 48)
    private(set) var seconds: TimeInterval = 0
    /// The one that is open, or was last.
    @ObservationIgnored private(set) var microphone: Microphone?
    #if os(macOS) && !STORE
    private let playback = Playback()
    #endif

    /// False if there is no access to the microphone.
    func start() async throws -> Bool {
        guard await AVAudioApplication.requestRecordPermission() else { return false }
        #if os(macOS) && !STORE
        await playback.pause()
        #endif
        let microphone: Microphone
        do {
            microphone = try await Task.detached {
                #if os(iOS)
                // Stops what is playing; `goOn` lets it go on.
                try AVAudioSession.sharedInstance().setCategory(.record)
                try AVAudioSession.sharedInstance().setActive(true)
                #endif
                return try Microphone()
            }.value
        } catch {
            goOn()
            throw error
        }
        guard !Task.isCancelled else { // closed meanwhile
            microphone.stop()
            try? FileManager.default.removeItem(at: microphone.file)
            goOn()
            return true
        }
        self.microphone = microphone
        (wave, seconds) = (Self.silence, 0)
        isRecording = true
        stayAwake(true)
        return true
    }

    func update() {
        guard isRecording, let microphone else { return }
        wave = wave.dropFirst() + [microphone.takePeak()]
        seconds = microphone.seconds
    }

    /// The iPhone would lock itself while the user speaks, which ends the recording.
    private func stayAwake(_ yes: Bool) {
        #if os(iOS)
        UIApplication.shared.isIdleTimerDisabled = yes
        #endif
    }

    /// What was playing before goes on.
    private func goOn() {
        #if os(macOS)
        #if !STORE
        Task { await playback.resume() }
        #endif
        #else
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    /// The recording, or nil if it is not wanted.
    @discardableResult
    func stop(keep: Bool) -> URL? {
        guard isRecording, let microphone else { return nil }
        microphone.stop()
        isRecording = false
        stayAwake(false)
        goOn()
        if !keep { try? FileManager.default.removeItem(at: microphone.file) }
        return keep ? microphone.file : nil
    }
}

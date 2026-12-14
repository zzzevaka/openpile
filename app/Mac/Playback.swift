#if !STORE // the App Store takes no private frameworks
import CoreAudio
import Foundation

/// Pauses music and video while the microphone is in use.
///
/// Opening the microphone of Bluetooth headphones switches them from the music profile to
/// the call profile, which has its own volume: whatever is playing can suddenly become
/// painfully loud. So the player is paused before the microphone opens, and goes on only
/// after the headphones have switched back.
///
/// macOS has no public API for the player of another app. The private MediaRemote framework
/// has one, but tells what is playing only to Apple's own programs, so it is asked through
/// `osascript`. If that stops working, nothing is paused.
actor Playback {
    private struct Paused {
        var app: String
        var bluetooth: Bool
        /// Sample rate of the output before the microphone opened; the call profile has a lower one.
        var rate: Double?
    }

    private var paused: Paused?
    /// Changes with every recording: a `resume` still waiting then gives up.
    private var recording = 0

    /// Before the microphone opens. A tenth of a second if nothing plays, about a second at most.
    func pause() async {
        recording += 1
        // Right after another recording the headphones may still be in the call profile.
        let rate = paused?.rate ?? Self.outputRate()
        if let app = await Self.script(["pause"]), !app.isEmpty {
            paused = Paused(app: app, bluetooth: Self.bluetoothInput(), rate: rate)
        }
    }

    /// After the microphone is closed.
    func resume() async {
        guard let paused else { return }
        let mine = recording
        if paused.bluetooth {
            try? await Task.sleep(for: .seconds(1.5)) // they need about this long
            for _ in 0..<35 where (Self.outputRate() ?? 0) < (paused.rate ?? 0) { try? await Task.sleep(for: .milliseconds(100)) }
        }
        guard mine == recording else { return }
        self.paused = nil
        _ = await Self.script(["play", paused.app])
    }

    /// `pause`: pauses what is playing and prints the app's id, or nothing if nothing was.
    /// `play <app>`: continues, unless another app took over or something plays already.
    private static let source = """
    ObjC.import('Foundation');
    function run(argv) {
      $.NSBundle.bundleWithPath('/System/Library/PrivateFrameworks/MediaRemote.framework/').load;
      ObjC.bindFunction('MRMediaRemoteSendCommand', ['bool', ['int', 'id']]);
      const PLAY = 0, PAUSE = 1;
      const now = $.NSClassFromString('MRNowPlayingRequest');
      const app = () => ObjC.unwrap(now.localNowPlayingPlayerPath.client.bundleIdentifier) || '';
      if (argv[0] === 'pause') {
        if (!now.localIsPlaying) return '';
        const playing = app();
        $.MRMediaRemoteSendCommand(PAUSE, $());
        for (let i = 0; i < 20 && now.localIsPlaying; i++) delay(0.05);
        delay(0.2); // the sound fades out
        return playing;
      }
      if (!now.localIsPlaying && app() === argv[1]) $.MRMediaRemoteSendCommand(PLAY, $());
      return '';
    }
    """

    /// What the script prints; nil if it fails or hangs. Recording must not wait for it.
    private static func script(_ arguments: [String]) async -> String? {
        let tool = Process(), output = Pipe()
        tool.executableURL = URL(filePath: "/usr/bin/osascript")
        tool.arguments = ["-l", "JavaScript", "-e", source] + arguments
        (tool.standardInput, tool.standardOutput, tool.standardError) = (FileHandle.nullDevice, output, FileHandle.nullDevice)
        let timeout = Task {
            try await Task.sleep(for: .seconds(3))
            tool.terminate()
        }
        defer { timeout.cancel() }
        let ended = await withCheckedContinuation { done in
            tool.terminationHandler = { done.resume(returning: $0.terminationStatus == 0) }
            do { try tool.run() } catch { done.resume(returning: false) }
        }
        guard ended, let data = try? output.fileHandleForReading.readToEnd() else { return nil }
        return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func bluetoothInput() -> Bool {
        guard let device = defaultDevice(kAudioHardwarePropertyDefaultInputDevice) else { return false }
        let transport: UInt32? = property(device, kAudioDevicePropertyTransportType, 0)
        return transport == kAudioDeviceTransportTypeBluetooth || transport == kAudioDeviceTransportTypeBluetoothLE
    }

    private static func outputRate() -> Double? {
        defaultDevice(kAudioHardwarePropertyDefaultOutputDevice).flatMap { property($0, kAudioDevicePropertyNominalSampleRate, 0) }
    }

    private static func defaultDevice(_ selector: AudioObjectPropertySelector) -> AudioObjectID? {
        property(AudioObjectID(kAudioObjectSystemObject), selector, 0)
    }

    /// `T` is the type that CoreAudio documents for the property.
    private static func property<T: BitwiseCopyable>(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, _ empty: T) -> T? {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        var value = empty
        var size = UInt32(MemoryLayout<T>.size)
        return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value) == noErr ? value : nil
    }
}
#endif

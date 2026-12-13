import AVFoundation
import CryptoKit
import Network
import PosWhisper
import UIKit

/// Speech recognition with whisper.cpp. The model is in memory only while there is work.
actor Speech {
    static let shared = Speech()
    private var whisper: OpaquePointer?

    func transcribe(_ recording: URL) throws -> String {
        guard let model = SpeechModel.file else { throw MissingModel(Processor.speechMissing) }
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

/// The model file and its download.
@MainActor @Observable
final class SpeechModel: NSObject, URLSessionDownloadDelegate {
    static let shared = SpeechModel()

    nonisolated static let size: Int64 = 574_041_195
    nonisolated private static let name = "ggml-large-v3-turbo-q5_0.bin"
    nonisolated private static let sha256 = "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2"
    nonisolated private static let source =
        URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/\(name)")!
    nonisolated private static let folder = URL.applicationSupportDirectory.appending(path: "models", directoryHint: .isDirectory)

    /// Any whisper.cpp model in the folder will do, so that a smaller one can be tried.
    nonisolated static var file: URL? {
        let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        return files?.first { $0.pathExtension == "bin" }
    }

    private(set) var isReady = SpeechModel.file != nil
    /// 0 to 1 while downloading.
    private(set) var progress: Double?
    private(set) var error: String?
    /// The download goes on only there.
    private(set) var hasWiFi = true
    @ObservationIgnored private let network = NWPathMonitor()
    @ObservationIgnored private lazy var session: URLSession = {
        // Goes on while the app is in the background.
        let configuration = URLSessionConfiguration.background(withIdentifier: "speech-model")
        configuration.allowsExpensiveNetworkAccess = false
        return URLSession(configuration: configuration, delegate: self, delegateQueue: nil)
    }()

    /// Finds a download that was running when the app was closed.
    func resume() {
        guard !isReady else { return }
        if network.queue == nil {
            network.pathUpdateHandler = { path in
                let free = path.status == .satisfied && !path.isExpensive
                Task { @MainActor in self.hasWiFi = free }
            }
            network.start(queue: .global())
        }
        session.getAllTasks { tasks in
            let isRunning = !tasks.isEmpty
            Task { @MainActor in if isRunning, self.progress == nil { self.progress = 0 } }
        }
    }

    func download() {
        guard progress == nil else { return }
        (progress, error) = (0, nil)
        session.downloadTask(with: Self.source).resume()
    }

    nonisolated func urlSession(_: URLSession, downloadTask: URLSessionDownloadTask, didWriteData: Int64, totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        let part = Double(totalBytesWritten) / Double(Self.size)
        Task { @MainActor in progress = min(part, 1) }
    }

    nonisolated func urlSession(_: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        // The file is gone when this returns.
        let result = Result {
            guard try Self.hash(of: location) == Self.sha256 else { throw CoreError(message: "The downloaded file is damaged") }
            try FileManager.default.createDirectory(at: Self.folder, withIntermediateDirectories: true)
            var target = Self.folder.appending(path: Self.name)
            try? FileManager.default.removeItem(at: target)
            try FileManager.default.moveItem(at: location, to: target)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try target.setResourceValues(values)
        }
        Task { @MainActor in
            progress = nil
            switch result {
            case .success:
                isReady = true
                // Recognition needs the GPU, which an app in the background does not get.
                if UIApplication.shared.applicationState != .background { Stack.shared.activate() }
            case .failure(let e): error = e.localizedDescription
            }
        }
    }

    nonisolated func urlSession(_: URLSession, task: URLSessionTask, didCompleteWithError failure: (any Error)?) {
        guard let message = failure?.localizedDescription else { return }
        Task { @MainActor in (progress, error) = (nil, message) }
    }

    nonisolated private static func hash(of file: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: file)
        var hash = SHA256()
        while let part = try handle.read(upToCount: 4 << 20), !part.isEmpty { hash.update(data: part) }
        return hash.finalize().map { String(format: "%02x", $0) }.joined()
    }
}

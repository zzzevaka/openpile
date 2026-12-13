import CryptoKit
import Network
import UIKit

/// A model file and its download.
@MainActor @Observable
final class ModelFile: NSObject, URLSessionDownloadDelegate {
    /// Speech recognition.
    static let speech = ModelFile(
        "ggml-large-v3-turbo-q5_0.bin", size: 574_041_195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        from: "ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1"
    )
    static let qwen3VL4B = ModelFile(
        "Qwen3VL-4B-Instruct-Q4_K_M.gguf", size: 2_497_281_664, sha256: "66358cb18bb6b3b1b6675aa412c7a88ef01d228f481184d13668e5201c730a0a",
        from: "Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/1cd86afb9a95c410a6038ab3b40d8b578c892266"
    )
    static let qwen3VL2B = ModelFile(
        "Qwen3VL-2B-Instruct-Q4_K_M.gguf", size: 1_107_409_952, sha256: "089d75c52f4b7ffc56ba998ffc50aae89fcafc755f9e7208aacca281dca6c2ae",
        from: "Qwen/Qwen3-VL-2B-Instruct-GGUF/resolve/52d6c8ffea26cc873ac5ad116f8631268d7eb503"
    )
    static let qwen3VL8B = ModelFile(
        "Qwen3VL-8B-Instruct-Q4_K_M.gguf", size: 5_027_784_800, sha256: "67d1659bfe71b89d50b45a4ad1a9e5b997e5bb16ce5da66a6a6167abd569e9e2",
        from: "Qwen/Qwen3-VL-8B-Instruct-GGUF/resolve/f982a07559d4a2f6c8744d840bf6fccab30eea96"
    )
    static let all = [speech, qwen3VL2B, qwen3VL4B, qwen3VL8B]

    nonisolated let size: Int64
    nonisolated private let name: String
    nonisolated private let sha256: String
    nonisolated private let source: URL
    nonisolated private static let folder = URL.applicationSupportDirectory.appending(path: "models", directoryHint: .isDirectory)

    private init(_ name: String, size: Int64, sha256: String, from repository: String) {
        (self.name, self.size, self.sha256) = (name, size, sha256)
        source = URL(string: "https://huggingface.co/\(repository)/\(name)")!
        let file = Self.folder.appending(path: name)
        isReady = FileManager.default.fileExists(atPath: file.path(percentEncoded: false)) || (name.hasSuffix(".bin") && Self.speechFile != nil)
    }

    nonisolated var url: URL { Self.folder.appending(path: name) }

    /// Any whisper.cpp model in the folder will do, so that a smaller one can be tried.
    nonisolated static var speechFile: URL? {
        let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        return files?.first { $0.pathExtension == "bin" }
    }

    func delete() {
        try? FileManager.default.removeItem(at: url)
        isReady = false
    }

    private(set) var isReady: Bool
    /// 0 to 1 while downloading.
    private(set) var progress: Double?
    private(set) var error: String?
    /// The download goes on only there.
    private(set) var hasWiFi = true
    @ObservationIgnored private let network = NWPathMonitor()
    @ObservationIgnored private lazy var session: URLSession = {
        // Goes on while the app is in the background.
        let configuration = URLSessionConfiguration.background(withIdentifier: name)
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
        session.downloadTask(with: source).resume()
    }

    nonisolated func urlSession(_: URLSession, downloadTask: URLSessionDownloadTask, didWriteData: Int64, totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        let part = Double(totalBytesWritten) / Double(size)
        Task { @MainActor in progress = min(part, 1) }
    }

    nonisolated func urlSession(_: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        // The file is gone when this returns.
        let result = Result {
            guard try Self.hash(of: location) == sha256 else { throw CoreError(message: "The downloaded file is damaged") }
            try FileManager.default.createDirectory(at: Self.folder, withIntermediateDirectories: true)
            var target = Self.folder.appending(path: name)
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

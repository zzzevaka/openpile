import Foundation

enum CaptureKind: String, Codable {
    case text, screenshot, audio
}

/// Where the share sheet puts its captures: a folder that it shares with the app, which
/// takes them over when it runs. Only the app opens the database.
enum Inbox {
    struct Capture: Codable {
        var kind: CaptureKind
        var text: String?
        /// Next to the JSON.
        var file: String?
        /// UTC ms. "In an hour" counts from here.
        var at: Int64
    }

    static let group = "group.app.putonstack.ios"

    /// `folder`: only for tests.
    private static func inbox(_ folder: URL?) throws -> URL {
        if let folder { return folder }
        guard let root = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            throw CocoaError(.fileNoSuchFile)
        }
        let dir = root.appending(path: "inbox", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static func put(_ kind: CaptureKind, text: String?, data: Data? = nil, fileExtension: String = "", folder: URL? = nil) throws {
        let dir = try inbox(folder)
        let name = UUID().uuidString
        var capture = Capture(kind: kind, text: text, file: nil, at: Int64(Date.now.timeIntervalSince1970 * 1000))
        if let data {
            let file = "\(name).\(fileExtension)"
            try data.write(to: dir.appending(path: file), options: .atomic)
            capture.file = file
        }
        // Last: the app looks for the JSON.
        try JSONEncoder().encode(capture).write(to: dir.appending(path: "\(name).json"), options: .atomic)
    }

    /// Hands over what is there, the oldest first. What `take` throws on stays.
    static func takeAll(folder: URL? = nil, _ take: (Capture, URL?) throws -> Void) {
        guard let dir = try? inbox(folder),
              let files = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
        else { return }
        let captures = files.filter { $0.pathExtension == "json" }.compactMap { url -> (URL, Capture)? in
            guard let data = try? Data(contentsOf: url), let c = try? JSONDecoder().decode(Capture.self, from: data) else { return nil }
            return (url, c)
        }
        for (url, capture) in captures.sorted(by: { $0.1.at < $1.1.at }) {
            do {
                try take(capture, capture.file.map { dir.appending(path: $0) })
                try FileManager.default.removeItem(at: url)
            } catch {
                print("inbox: \(error)")
            }
        }
    }
}

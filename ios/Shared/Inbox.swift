import Foundation

enum AttachmentKind: String, Codable {
    case image, audio
    /// What the user wrote, if the note's text has become another one.
    case original
}

/// Where the share sheet puts its captures: a folder that it shares with the app, which
/// takes them over when it runs. Only the app opens the database.
enum Inbox {
    struct Capture: Codable {
        var text: String?
        /// Pictures, next to the JSON.
        var files: [String]?
        /// As captures were until a note could have several pictures.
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

    static func put(text: String?, pictures: [(data: Data, fileExtension: String)] = [], folder: URL? = nil) throws {
        let dir = try inbox(folder)
        let name = UUID().uuidString
        var files: [String] = []
        for (i, picture) in pictures.enumerated() {
            files.append("\(name)-\(i).\(picture.fileExtension)")
            try picture.data.write(to: dir.appending(path: files[i]), options: .atomic)
        }
        let capture = Capture(text: text, files: files, at: Int64(Date.now.timeIntervalSince1970 * 1000))
        // Last: the app looks for the JSON.
        try JSONEncoder().encode(capture).write(to: dir.appending(path: "\(name).json"), options: .atomic)
    }

    /// Hands over what is there, the oldest first. What `take` throws on stays.
    static func takeAll(folder: URL? = nil, _ take: (Capture, [URL]) throws -> Void) {
        guard let dir = try? inbox(folder),
              let files = try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
        else { return }
        let captures = files.filter { $0.pathExtension == "json" }.compactMap { url -> (URL, Capture)? in
            guard let data = try? Data(contentsOf: url), let c = try? JSONDecoder().decode(Capture.self, from: data) else { return nil }
            return (url, c)
        }
        for (url, capture) in captures.sorted(by: { $0.1.at < $1.1.at }) {
            do {
                try take(capture, (capture.files ?? [capture.file].compactMap { $0 }).map { dir.appending(path: $0) })
                try FileManager.default.removeItem(at: url)
            } catch {
                print("inbox: \(error)")
            }
        }
    }
}

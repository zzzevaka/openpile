import Foundation

struct Tag: Codable, Hashable, Identifiable {
    var id: String
    var name: String
}

struct Repeat: Codable, Hashable {
    enum Unit: String, Codable, CaseIterable { case minute, hour, day, week, month }
    var every: Int
    var unit: Unit
}

struct Reminder: Codable, Hashable {
    /// Local time without a zone, "2026-12-13T09:00".
    var start: String
    var `repeat`: Repeat?
    var nextAt: Int64?
}

struct Attachment: Codable, Hashable, Identifiable {
    var id: String
    var kind: AttachmentKind
    /// The name of the file; the original text has none.
    var path: String?
    /// Read in the picture, heard in the recording, or the original text itself.
    var text: String?
    /// The words of the recording are part of the note's text already.
    var inText: Bool
}

struct Item: Codable, Hashable, Identifiable {
    var id: String
    var createdAt: Int64
    var title: String
    var titleSource: String
    var text: String
    var textSource: String
    /// The text for the list, empty if the title says it all.
    var preview: String
    var attachments: [Attachment]
    var archived: Bool
    var tags: [Tag]
    var suggestedTags: [String]
    var jobStatus: String?
    var jobError: String?
    var reminder: Reminder?

    var isProcessing: Bool { jobStatus == "pending" || jobStatus == "running" }
    var date: Date { Date(ms: createdAt) }
}

/// Goes back to the core as it came.
struct Job: Codable {
    var id: String
    var itemId: String
    var attempts: Int
    var text: String?
    var attachments: [Attachment]
}

struct Claimed: Decodable {
    var job: Job
    var canRetry: Bool
}

struct Card: Codable {
    var title = ""
    var description = ""
    var tags: [String] = []
    var imageText = ""
}

struct Question: Codable {
    var system: String
    var user: String
}

struct Planned: Codable {
    var at: Int64
    var title: String
    var body: String
}

extension Date {
    init(ms: Int64) { self.init(timeIntervalSince1970: Double(ms) / 1000) }
}

struct CoreError: LocalizedError {
    var message: String
    var errorDescription: String? { message }
}

/// The Rust core (crates/mobile): one function, JSON in and out. Safe on any thread.
final class Core: @unchecked Sendable {
    private let handle: OpaquePointer

    init(database: URL) throws {
        guard let handle = pos_open(database.path(percentEncoded: false)) else {
            throw CoreError(message: "The database cannot be opened")
        }
        self.handle = handle
        updateTimeZone()
    }

    /// The core cannot find it out by itself on a phone and would take all times for UTC.
    func updateTimeZone() {
        NSTimeZone.resetSystemTimeZone() // it may have changed since the app was last in front
        do { try run("time_zone", ["name": TimeZone.current.identifier]) } catch { print("time zone: \(error)") }
    }

    private struct Answer<T: Decodable>: Decodable {
        var ok: T?
        var error: String?
    }

    /// `do` names the request; nil arguments are left out. The result is nil for JSON's null.
    func ask<T: Decodable>(_ request: String, _ arguments: [String: (any Encodable)?] = [:], as: T.Type = T.self) throws -> T? {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        var fields: [String: Any] = ["do": request]
        for case let (key, value?) in arguments {
            fields[key] = try JSONSerialization.jsonObject(with: encoder.encode(value), options: .fragmentsAllowed)
        }
        let json = String(decoding: try JSONSerialization.data(withJSONObject: fields), as: UTF8.self)
        guard let raw = pos_call(handle, json) else { throw CoreError(message: "no answer") }
        defer { pos_free(raw) }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let answer = try decoder.decode(Answer<T>.self, from: Data(bytes: raw, count: strlen(raw)))
        if let error = answer.error { throw CoreError(message: error) }
        return answer.ok
    }

    private struct Ignored: Decodable { init(from: Decoder) {} }

    func run(_ request: String, _ arguments: [String: (any Encodable)?] = [:]) throws {
        _ = try ask(request, arguments, as: Ignored.self)
    }
}

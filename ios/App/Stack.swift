import SwiftUI

/// The notes on screen, and everything that changes them.
@MainActor @Observable
final class Stack {
    static let shared = Stack()

    private(set) var items: [Item] = []
    private(set) var allTags: [String] = []
    var query = "" { didSet { reload() } }
    var error: String?
    /// Opened from a notification.
    var path: [String] = []

    let core: Core
    let files: URL
    @ObservationIgnored private lazy var processor = Processor(stack: self)

    private init() {
        let data = URL.applicationSupportDirectory.appending(path: "Put On Stack", directoryHint: .isDirectory)
        files = data.appending(path: "attachments", directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(at: files, withIntermediateDirectories: true)
            core = try Core(database: data.appending(path: "putonstack.sqlite"))
            try core.run("recover")
        } catch {
            fatalError("storage: \(error)")
        }
        reload()
    }

    /// Runs a change, shows its error and the new state.
    private func change(_ body: () throws -> Void) {
        do { try body() } catch { self.error = error.localizedDescription }
        reload()
    }

    func reload() {
        do {
            items = try core.ask("list", ["query": query.isEmpty ? nil : query]) ?? []
            allTags = (try core.ask("tags", as: [Tag].self) ?? []).map(\.name)
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// Attachments are kept by name: the app's folder moves with every update.
    func url(of item: Item) -> URL? { item.attachmentPath.map { files.appending(path: $0) } }

    func add(_ kind: CaptureKind, text: String? = nil, file: URL? = nil, at: Int64? = nil) throws {
        var name: String?
        if let file {
            name = "\(UUID().uuidString).\(file.pathExtension)"
            try FileManager.default.moveItem(at: file, to: files.appending(path: name!))
        }
        try core.run("create", ["kind": kind, "text": text, "file": name, "at": at])
        reload()
        process()
    }

    func addNote(_ text: String) { change { try add(.text, text: text) } }

    func addPicture(_ data: Data, comment: String?) {
        change {
            let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
            try data.write(to: file)
            try add(.screenshot, text: comment, file: file)
        }
    }

    func addRecording(_ file: URL) { change { try add(.audio, file: file) } }

    func takeInbox() {
        Inbox.takeAll { capture, file in
            try add(capture.kind, text: capture.text, file: file, at: capture.at)
        }
    }

    func delete(_ item: Item) {
        change {
            try core.run("delete", ["id": item.id])
            if let url = url(of: item) { try? FileManager.default.removeItem(at: url) }
        }
        Notifications.update(core)
    }

    /// nil: back to the version of the AI.
    func set(_ field: String, of item: Item, to value: String?) {
        change { try core.run("set_field", ["id": item.id, "field": field, "value": value]) }
        Notifications.update(core)
    }

    func addTag(_ name: String, to item: Item) { change { try core.run("add_tag", ["id": item.id, "name": name]) } }
    func removeTag(_ tag: Tag, from item: Item) { change { try core.run("remove_tag", ["id": item.id, "tag": tag.id]) } }

    func remind(_ item: Item, at start: Date, repeating: Repeat?) throws {
        try core.run("set_reminder", ["id": item.id, "start": Self.local.string(from: start), "repeat": repeating])
        reload()
        Task { await Notifications.allow(core) }
    }

    func removeReminder(of item: Item) {
        change { try core.run("remove_reminder", ["id": item.id]) }
        Notifications.update(core)
    }

    /// The format of `Reminder.start`.
    nonisolated static let local: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd'T'HH:mm:ss"
        return f
    }()

    func process() { processor.wake() }

    /// The app has come to the front.
    func activate() {
        takeInbox()
        if AppleModel.isReady { try? core.run("requeue", ["error": Processor.modelMissing]) }
        if SpeechModel.shared.isReady { try? core.run("requeue", ["error": Processor.speechMissing]) }
        reload()
        process()
        Notifications.update(core)
    }
}

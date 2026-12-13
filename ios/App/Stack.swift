import SwiftUI

/// The notes on screen, and everything that changes them.
@MainActor @Observable
final class Stack {
    static let shared = Stack(data: .applicationSupportDirectory.appending(path: "Put On Stack", directoryHint: .isDirectory))

    private(set) var items: [Item] = []
    private(set) var archive: [Item] = []
    private(set) var allTags: [String] = []
    var query = "" { didSet { reload() } }
    var archiveQuery = "" { didSet { reload() } }
    var error: String?
    var path: [Screen] = []

    enum Screen: Hashable {
        case note(String)
        case archive
    }

    let core: Core
    let files: URL
    private let services: Services
    @ObservationIgnored private(set) lazy var processor = Processor(stack: self, services: services)

    init(data: URL, services: Services = Services()) {
        self.services = services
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
            archive = try core.ask("list", ["query": archiveQuery.isEmpty ? nil : archiveQuery, "archived": true]) ?? []
            allTags = (try core.ask("tags", as: [Tag].self) ?? []).map(\.name)
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// Any note, also one that a search has filtered out of `items`.
    func item(_ id: String) -> Item? { (try? core.ask("get", ["id": id], as: Item.self)) ?? nil }

    func find(_ query: String) -> [Item] { (try? core.ask("list", ["query": query], as: [Item].self)) ?? [] }

    /// Attachments are kept by name: the app's folder moves with every update.
    func url(of attachment: Attachment) -> URL? { attachment.path.map { files.appending(path: $0) } }

    /// A file for a note; `text`: what was heard in it, if the note's text has it already.
    struct NewFile {
        var kind: AttachmentKind
        var url: URL
        var text: String?
    }

    private struct Kept: Encodable {
        var kind: AttachmentKind
        var path: String
        var text: String?
    }

    func add(text: String? = nil, files new: [NewFile] = [], at: Int64? = nil) throws {
        try keeping(new) { try core.run("create", ["text": text, "files": $0, "at": at]) }
        reload()
        process()
    }

    /// A note that Siri has taken apart already. Returns its id.
    func add(text: String, files new: [NewFile], tags: [String], remindAt start: Date?, repeating: Repeat?) throws -> String {
        var id = ""
        try keeping(new) { id = try core.ask("create", ["text": text, "files": $0], as: String.self) ?? "" }
        for tag in tags { try core.run("add_tag", ["id": id, "name": tag]) }
        if let start { try core.run("set_reminder", ["id": id, "start": Self.local.string(from: start), "repeat": repeating]) }
        reload()
        process()
        if start != nil { remindersChanged(new: true) }
        return id
    }

    /// Moves the files to the attachments, each under a name of its own; back if `body` fails.
    private func keeping(_ new: [NewFile], _ body: ([Kept]) throws -> Void) throws {
        var moved: [(from: URL, to: URL)] = []
        do {
            let kept = try new.map { file in
                let name = "\(UUID().uuidString).\(file.url.pathExtension)"
                let to = files.appending(path: name)
                try FileManager.default.moveItem(at: file.url, to: to)
                moved.append((file.url, to))
                return Kept(kind: file.kind, path: name, text: file.text)
            }
            try body(kept)
        } catch {
            for (from, to) in moved { try? FileManager.default.moveItem(at: to, to: from) }
            throw error
        }
    }

    func addNote(_ text: String, pictures: [Data] = [], recordings: [NewFile] = []) {
        change { try add(text: text, files: recordings + pictures.map(Self.file)) }
    }

    func addPictures(_ pictures: [Data], to item: Item) {
        change {
            for picture in pictures {
                try keeping([Self.file(of: picture)]) { try core.run("attach", ["id": item.id, "file": $0[0]]) }
            }
        }
        process()
    }

    func remove(_ attachment: Attachment) {
        change { try core.run("detach", ["id": attachment.id]) }
        removeLeftovers()
    }

    /// The files of what has been deleted.
    private func removeLeftovers() {
        for leftover in (try? core.ask("leftovers", as: [[String]].self)) ?? [] where leftover.count == 2 {
            let file = files.appending(path: leftover[1])
            try? FileManager.default.removeItem(at: file)
            if !FileManager.default.fileExists(atPath: file.path(percentEncoded: false)) { try? core.run("forget", ["id": leftover[0]]) }
        }
    }

    /// A picture as a temporary file. Its type is read from the content, whatever the name says.
    static func file(of picture: Data) throws -> NewFile {
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
        try picture.write(to: file)
        return NewFile(kind: .image, url: file)
    }

    func takeInbox() {
        Inbox.takeAll { capture, files in
            try add(text: capture.text, files: files.map { NewFile(kind: .image, url: $0) }, at: capture.at)
        }
    }

    func delete(_ item: Item) {
        change { try core.run("delete", ["id": item.id]) }
        removeLeftovers()
        remindersChanged()
    }

    /// To the archive, where it does not remind, or back to the stack.
    func setArchived(_ item: Item, _ archived: Bool) {
        change { try core.run("archive", ["id": item.id, "archived": archived]) }
        remindersChanged()
    }

    /// nil: back to the version of the AI.
    func set(_ field: String, of item: Item, to value: String?) {
        change { try core.run("set_field", ["id": item.id, "field": field, "value": value]) }
        remindersChanged()
    }

    func processAgain(_ item: Item) {
        change { try core.run("redo_note", ["id": item.id]) }
        process()
    }

    func addTag(_ name: String, to item: Item) { change { try core.run("add_tag", ["id": item.id, "name": name]) } }
    func removeTag(_ tag: Tag, from item: Item) { change { try core.run("remove_tag", ["id": item.id, "tag": tag.id]) } }

    func remind(_ item: Item, at start: Date, repeating: Repeat?) throws {
        try core.run("set_reminder", ["id": item.id, "start": Self.local.string(from: start), "repeat": repeating])
        reload()
        remindersChanged(new: true)
    }

    func removeReminder(of item: Item) {
        change { try core.run("remove_reminder", ["id": item.id]) }
        remindersChanged()
    }

    /// The format of `Reminder.start`.
    nonisolated static let local: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd'T'HH:mm:ss"
        return f
    }()

    private func remindersChanged(new: Bool = false) {
        Task { [services, core] in await services.remindersChanged(core, new) }
    }

    func process() { processor.wake() }

    /// The app has come to the front.
    func activate() {
        core.updateTimeZone()
        takeInbox()
        removeLeftovers()
        if services.modelReady() {
            try? core.run("requeue", ["error": Processor.modelMissing])
        }
        reload()
        process()
        remindersChanged()
    }
}

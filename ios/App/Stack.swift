import SwiftUI

/// The notes on screen, and everything that changes them.
@MainActor @Observable
final class Stack {
    static let shared = Stack(data: .applicationSupportDirectory.appending(path: "Put On Stack", directoryHint: .isDirectory))

    private(set) var items: [Item] = []
    private(set) var allTags: [String] = []
    var query = "" { didSet { reload() } }
    var error: String?
    /// Opened from a notification.
    var path: [String] = []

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
            model = try core.ask("get_setting", ["key": Self.modelKey], as: String.self).flatMap(CardModelChoice.init) ?? .apple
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

    /// Returns the id of the new note.
    @discardableResult
    func add(_ kind: CaptureKind, text: String? = nil, file: URL? = nil, at: Int64? = nil) throws -> String {
        let id = try core.ask("create", ["kind": kind, "text": text, "file": file.map(keep), "at": at], as: String.self)
        reload()
        process()
        return id ?? ""
    }

    func attach(_ picture: URL, to id: String) throws {
        try core.run("attach", ["id": id, "file": keep(picture)])
        reload()
        process()
    }

    /// Moves a file to the attachments under a name of its own.
    private func keep(_ file: URL) throws -> String {
        let name = "\(UUID().uuidString).\(file.pathExtension)"
        try FileManager.default.moveItem(at: file, to: files.appending(path: name))
        return name
    }

    /// A note is text with or without a picture, however it was entered.
    func addNote(_ text: String, picture: Data?) {
        change { try add(picture == nil ? .text : .screenshot, text: text, file: picture.map(Self.file)) }
    }

    /// Dictated and saved at once: the words follow when they have been recognized.
    func addRecording(_ file: URL) { change { try add(.audio, file: file) } }

    func addPicture(_ data: Data, to item: Item) { change { try attach(Self.file(of: data), to: item.id) } }

    /// A picture as a temporary file. Its type is read from the content, whatever the name says.
    static func file(of picture: Data) throws -> URL {
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
        try picture.write(to: file)
        return file
    }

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

    /// For cards and reminders. Notes that the last one gave no card get another chance.
    var model: CardModelChoice {
        didSet {
            guard model != oldValue else { return }
            change {
                try core.run("set_setting", ["key": Self.modelKey, "value": model.rawValue])
                languageRefused = false
                for item in items where item.lacksCard { try core.run("redo_note", ["id": item.id]) }
            }
            activate()
        }
    }
    private static let modelKey = "card_model"

    /// The model has refused a note for its language: time to offer another one.
    var languageRefused = UserDefaults.standard.bool(forKey: "languageRefused") {
        didSet { UserDefaults.standard.set(languageRefused, forKey: "languageRefused") }
    }

    /// The app has come to the front.
    func activate() {
        takeInbox()
        if services.modelReady(model) {
            try? core.run("requeue", ["error": Processor.modelMissing])
            try? core.run("redo", ["model": Processor.noModel])
        }
        if ModelFile.speech.isReady { try? core.run("requeue", ["error": Processor.speechMissing]) }
        reload()
        process()
        remindersChanged()
    }
}

import SwiftUI

/// The notes on screen, and everything that changes them.
@MainActor @Observable
final class Stack {
    static let shared = Stack(data: folder)

    /// The name that the app once had: the notes are there. The identifiers have it, too, see docs/DEVELOPMENT.md.
    nonisolated static let folder = URL.applicationSupportDirectory.appending(path: "Put On Stack", directoryHint: .isDirectory)
    nonisolated static let database = folder.appending(path: "putonstack.sqlite")

    private(set) var lists: [Place: [Item]] = [:]
    private(set) var folders: [Folder] = []
    /// The name of a folder that the user is asked for.
    var naming: Naming?

    struct Naming {
        /// Nil: a new one.
        var folder: Folder?
        /// Moved to the new folder.
        var item: Item?
    }

    /// What is searched for in each place.
    var queries: [Place: String] = [:] { didSet { reload() } }
    var error: String?
    var path: [Screen] = []

    enum Screen: Hashable {
        case note(String)
        case place(Place)
    }

    /// In the order of the menus.
    var places: [Place] { [.stack] + folders.map(\.place) + [.archive] }

    func name(of place: Place) -> String {
        switch place {
        case .stack: "Stack"
        case .folder(let id): folders.first { $0.id == id }?.name ?? ""
        case .archive: String(localized: "Archive")
        }
    }

    func items(in place: Place) -> [Item] { lists[place] ?? [] }

    /// A folder that opens only after Face ID, Touch ID or the password.
    func isLocked(_ place: Place) -> Bool {
        guard case .folder(let id) = place else { return false }
        return folders.first { $0.id == id }?.locked ?? false
    }
    func query(in place: Place) -> String { queries[place] ?? "" }
    func search(in place: Place) -> Binding<String> { Binding { self.query(in: place) } set: { self.queries[place] = $0 } }

    let storage: Storage
    let files: URL
    private let services: Services
    @ObservationIgnored private var sync: Sync?
    /// The tags in use, read when a tag is typed and again after a change.
    @ObservationIgnored private var tagNames: [String]?
    @ObservationIgnored private var openTagNames: [String]?
    @ObservationIgnored private(set) lazy var processor = Processor(stack: self, services: services)

    init(data: URL, services: Services = Services()) {
        self.services = services
        files = data.appending(path: "attachments", directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(at: files, withIntermediateDirectories: true)
            storage = try Storage(data.appending(path: "putonstack.sqlite"))
            try storage.recover()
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

    /// With the user's other devices, from now on.
    func startSync() {
        sync = Sync(storage: storage, files: files) { [weak self] gone in
            guard let self else { return }
            removeFiles(gone)
            reload()
            // Waited for, not left to a task: woken in the background by iCloud, the app may be suspended right
            // after, and a note archived or deleted on another device would go on reminding here.
            await services.remindersChanged(storage, false)
            // The permission is asked for here too: the reminder was set on another device. Not waited for: the
            // question may wait for the user.
            if (try? !storage.itemsToRemind().isEmpty) ?? false { remindersChanged(new: true) }
        }
    }

    func reload() {
        sync?.push()
        (tagNames, openTagNames) = (nil, nil)
        do {
            folders = try storage.folders()
            var new: [Place: [Item]] = [:]
            for place in places { new[place] = try storage.items(in: place, query: query(in: place)) }
            lists = new
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// Any note, also one that a search has filtered out.
    func item(_ id: String) -> Item? { try? storage.item(id) }

    /// Whether a notification of the note is still wanted: it may have been archived, deleted or its reminder
    /// removed on another device before this one has heard of it.
    func reminds(_ id: String) -> Bool {
        guard let item = item(id) else { return false }
        return item.place != .archive && item.reminder != nil
    }

    func find(_ query: String) -> [Item] { (try? storage.items(in: .stack, query: query)) ?? [] }

    /// Attachments are kept by name: the app's folder moves with every update.
    func url(of attachment: Attachment) -> URL? { attachment.path.map { files.appending(path: $0) } }

    /// A file for a note; `text`: what was heard in it, if the note's text has it already.
    struct NewFile: Equatable {
        var kind: AttachmentKind
        var url: URL
        var text: String?
    }

    func add(text: String? = nil, files new: [NewFile] = [], in place: Place = .stack, at: Date = .now) throws {
        _ = try keeping(new) { try storage.create(text, files: $0, in: place, at: at) }
        reload()
        process()
    }

    /// A note that Siri has taken apart already. Returns its id.
    func add(text: String, files new: [NewFile], tags: [String], remindAt start: Date?, repeating: Repeat?) throws -> String {
        let id = try keeping(new) { try storage.create(text, files: $0) }
        for tag in tags { try storage.addTag(tag, to: id) }
        if let start { try storage.remind(id, at: LocalTime(start, in: .current).text, repeating: repeating) }
        reload()
        process()
        if start != nil { remindersChanged(new: true) }
        return id
    }

    /// Moves the files to the attachments, each under a name of its own; back if `body` fails.
    private func keeping<T>(_ new: [NewFile], _ body: ([Storage.NewFile]) throws -> T) throws -> T {
        var moved: [(from: URL, to: URL)] = []
        do {
            let kept = try new.map { file in
                let name = "\(UUID().uuidString).\(file.url.pathExtension)"
                let to = files.appending(path: name)
                try FileManager.default.moveItem(at: file.url, to: to)
                moved.append((file.url, to))
                return Storage.NewFile(kind: file.kind, path: name, text: file.text)
            }
            return try body(kept)
        } catch {
            for (from, to) in moved { try? FileManager.default.moveItem(at: to, to: from) }
            throw error
        }
    }

    func addNote(_ text: String, files: [NewFile] = [], in place: Place = .stack) {
        change { try add(text: text, files: files, in: place) }
    }

    func addPictures(_ pictures: [NewFile], to item: Item) {
        change {
            for picture in pictures {
                _ = try keeping([picture]) { try storage.attach($0[0], to: item.id) }
            }
        }
        process()
    }

    func remove(_ attachment: Attachment) {
        change { removeFiles([try storage.detach(attachment.id)]) }
    }

    private func removeFiles(_ names: [String]) {
        for name in names { try? FileManager.default.removeItem(at: files.appending(path: name)) }
    }

    #if os(iOS)
    private func takeInbox() {
        Inbox.takeAll { capture, files in
            try add(text: capture.text, files: files.map { NewFile(kind: .image, url: $0) }, at: Date(timeIntervalSince1970: Double(capture.at) / 1000))
        }
    }
    #endif

    func delete(_ item: Item) {
        change { removeFiles(try storage.delete(item.id)) }
        remindersChanged()
    }

    func move(_ item: Item, to place: Place) {
        change { try storage.move(item.id, to: place) }
        remindersChanged()
    }

    /// Nil where the order is not the user's to change: the archive has its own, and a search shows only some of the notes.
    func reorder(in place: Place) -> ((IndexSet, Int) -> Void)? {
        guard place != .archive, query(in: place).isEmpty else { return nil }
        return { [self] from, to in
            let items = items(in: place)
            guard let dragged = from.first.map({ items[$0] }) else { return }
            let upper = items[..<to].last { $0.id != dragged.id }
            change { try storage.move(dragged.id, below: upper?.id) }
        }
    }

    /// Creates the folder or gives it another name.
    func setFolder(_ naming: Naming, name: String) {
        change {
            let folder = try storage.setFolder(naming.folder?.id, name: name)
            if let item = naming.item { try storage.move(item.id, to: folder.place) }
        }
        if naming.item != nil { remindersChanged() } // it may come from the archive
    }

    func lock(_ folder: Folder, _ locked: Bool) { change { try storage.lockFolder(folder.id, locked) } }

    /// Its notes go back to the stack.
    func delete(_ folder: Folder) {
        path.removeAll { $0 == .place(folder.place) }
        change { try storage.deleteFolder(folder.id) }
    }

    func set(_ field: Storage.Field, of item: Item, to value: String) {
        // Deleted while it was being edited: the end of the editing comes after that.
        guard self.item(item.id) != nil else { return }
        change { try storage.set(field, of: item.id, to: value) }
        remindersChanged()
    }

    func processAgain(_ item: Item) {
        change { try storage.redo(item.id) }
        process()
    }

    func addComment(_ text: String, to item: Item) { change { try storage.addComment(text, to: item.id) } }
    func delete(_ comment: Comment) { change { try storage.deleteComment(comment.id) } }

    /// While a tag is typed.
    /// `hidingLocked`: not the tags that only notes of locked folders have.
    func tags(completing typed: String, for item: Item, hidingLocked: Bool) -> [String] {
        guard TagName.key(typed) != nil else { return [] }
        if tagNames == nil {
            tagNames = ((try? storage.tags()) ?? []).map(\.name)
            openTagNames = ((try? storage.tags(hidingLocked: true)) ?? []).map(\.name)
        }
        return TagName.completions(of: typed, among: (hidingLocked ? openTagNames : tagNames) ?? [], besides: item.tags.map(\.name))
    }

    func addTag(_ name: String, to item: Item) { change { try storage.addTag(name, to: item.id) } }
    func removeTag(_ tag: Tag, from item: Item) { change { try storage.removeTag(tag.id, from: item.id) } }

    func remind(_ item: Item, at start: Date, repeating: Repeat?) throws {
        try storage.remind(item.id, at: LocalTime(start, in: .current).text, repeating: repeating)
        reload()
        remindersChanged(new: true)
    }

    func removeReminder(of item: Item) {
        change { try storage.removeReminder(of: item.id) }
        remindersChanged()
    }

    private func remindersChanged(new: Bool = false) {
        Task { [services, storage] in await services.remindersChanged(storage, new) }
    }

    func process() { processor.wake() }

    /// The app has come to the front; on the Mac also now and then.
    func activate() {
        NSTimeZone.resetSystemTimeZone() // it may have changed since the app was last in front
        #if os(iOS)
        takeInbox()
        #endif
        if services.modelReady() {
            try? storage.requeue(Processor.modelMissing)
        }
        reload()
        process()
        remindersChanged()
        sync?.fetch()
    }
}

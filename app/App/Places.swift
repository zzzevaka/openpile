import SwiftUI

extension Place {
    var symbol: String {
        switch self {
        case .stack: "square.stack.3d.up"
        case .folder: "folder"
        case .archive: "archivebox"
        }
    }
}

/// What opens the stack, a folder or the archive, and changes the folders.
struct PlacesMenu: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    let current: Place
    let open: (Place) -> Void
    @State private var deleting: Folder?

    /// The open one. A locked folder that is not open yet cannot be changed: deleted, its notes would be on the stack.
    private var folder: Folder? { stack.folders.first { $0.place == current && !lock.keepsClosed($0.place, of: stack) } }

    var body: some View {
        Menu("Folders", systemImage: current == .stack ? "folder" : stack.isLocked(current) ? "lock" : current.symbol) {
            Picker("Folders", selection: Binding { current } set: { open($0) }) {
                ForEach(stack.places, id: \.self) { Label(stack.name(of: $0), systemImage: stack.isLocked($0) ? "lock" : $0.symbol).tag($0) }
            }
            .pickerStyle(.inline).labelsHidden()
            Divider()
            Button("New folder…", systemImage: "folder.badge.plus") { stack.naming = .init() }
            if let folder {
                Button("Rename folder…", systemImage: "pencil") { stack.naming = .init(folder: folder) }
                Toggle(Lock.name, systemImage: "lock", isOn: Binding { folder.locked } set: { on in
                    Task { if await lock.allow(locking: on) { stack.lock(folder, on) } }
                })
                Button("Delete folder…", systemImage: "trash", role: .destructive) { deleting = folder }
            }
        }
        .help("Folders")
        .confirmationDialog("Delete the folder?", isPresented: .init(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), presenting: deleting) { folder in
            Button("Delete folder", role: .destructive) {
                open(.stack)
                stack.delete(folder)
            }
        } message: { _ in Text("Its notes go back to the stack.") }
    }
}

/// Asks for the name of a folder when `Stack.naming` says so.
struct FolderNaming: ViewModifier {
    @Environment(Stack.self) private var stack
    @State private var name = ""

    func body(content: Content) -> some View {
        content.alert(stack.naming?.folder == nil ? "New folder" : "Rename folder", isPresented: .init(get: { stack.naming != nil }, set: { if !$0 { stack.naming = nil } }), presenting: stack.naming) { naming in
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") { stack.setFolder(naming, name: name) }
        }
        .onChange(of: stack.naming != nil) { if let naming = stack.naming { name = naming.folder?.name ?? "" } }
    }
}

/// Puts a note into another place.
struct MoveButtons: View {
    @Environment(Stack.self) private var stack
    let item: Item
    var done: () -> Void = {}

    var body: some View {
        Menu("Move to", systemImage: "folder") {
            ForEach(stack.places.filter { $0 != item.place && $0 != .archive }, id: \.self) { place in
                Button(stack.name(of: place), systemImage: place.symbol) { move(to: place) }
            }
            Divider()
            Button("New folder…", systemImage: "folder.badge.plus") { stack.naming = .init(item: item) }
        }
        if item.place != .archive { Button("Move to Archive", systemImage: Place.archive.symbol) { move(to: .archive) } }
    }

    private func move(to place: Place) {
        withAnimation { stack.move(item, to: place) }
        done()
    }
}

/// Swipe to the left to delete, to the right to archive, or to bring back from the archive.
struct NoteActions: ViewModifier {
    @Environment(Stack.self) private var stack
    let item: Item
    /// Off while the notes are put in order: a long press would open it instead of lifting the note.
    var menu = true

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .trailing) { delete }
            .swipeActions(edge: .leading) {
                let back = item.place == .archive
                Button(back ? "Move to Stack" : "Move to Archive", systemImage: (back ? Place.stack : .archive).symbol) {
                    withAnimation { stack.move(item, to: back ? .stack : .archive) }
                }
                .tint(.indigo)
            }
            .contextMenu {
                if menu {
                    MoveButtons(item: item)
                    Divider()
                    delete
                }
            }
    }

    private var delete: some View {
        Button("Delete", systemImage: "trash", role: .destructive) { stack.delete(item) }
    }
}

/// What a list without notes says.
struct EmptyList: View {
    @Environment(Stack.self) private var stack
    let place: Place

    var body: some View {
        if !stack.items(in: place).isEmpty {
            EmptyView()
        } else if !stack.query(in: place).isEmpty {
            ContentUnavailableView.search
        } else {
            ContentUnavailableView("Empty", systemImage: place.symbol, description: place == .archive ? Text("Swipe a note to the right to put it here.") : nil)
        }
    }
}

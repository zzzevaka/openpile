import SwiftUI

struct StackView: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    @Environment(\.scenePhase) private var phase
    @State private var composing = false
    @State private var cover = Cover()
    private let launcher = Launcher.shared

    var body: some View {
        @Bindable var stack = stack
        Group {
            NavigationStack(path: $stack.path) {
                PlaceView(place: .stack)
                    .navigationTitle("OpenPile")
                    .navigationDestination(for: Stack.Screen.self) { screen in
                        switch screen {
                        case .note(let id): NoteView(id: id)
                        case .place(let place): PlaceView(place: place).navigationTitle(stack.name(of: place)).toolbar { tools }
                        }
                    }
                    .toolbar { tools }
            }
        }
        .onChange(of: launcher.newNote, initial: true) {
            guard launcher.newNote else { return }
            (composing, launcher.newNote) = (true, false)
        }
        // Here, so that a note that is being written stays when a folder is locked.
        .sheet(isPresented: $composing) { ComposeView(place: place) }
        .modifier(FolderNaming())
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
        }
        .onChange(of: phase, initial: true) {
            switch phase {
            case .active:
                cover.hide()
            case .background: lock.lock()
            default: break
            }
            if phase != .active, showsLocked { cover.show() }
        }
        .onChange(of: composing) {
            // The Action button opens it only after the question.
            if composing { lock.stopAsking() }
        }
    }

    /// A locked folder or one of its notes is open: the app switcher's picture of the app must not show it.
    private var showsLocked: Bool {
        stack.path.contains { screen in
            switch screen {
            case .place(let place): stack.isLocked(place)
            case .note(let id): stack.item(id).map { stack.isLocked($0.place) } ?? false
            }
        }
    }

    /// The one that is open, also under an open note.
    private var place: Place {
        for case .place(let place) in stack.path.reversed() { return place }
        return .stack
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            PlacesMenu(current: place) { stack.path = $0 == .stack ? [] : [.place($0)] }
        }
        DefaultToolbarItem(kind: .search, placement: .bottomBar)
        ToolbarSpacer(.flexible, placement: .bottomBar)
        ToolbarItem(placement: .bottomBar) {
            Button("New note", systemImage: "square.and.pencil") { composing = true }
        }
    }
}

/// The stack, a folder or the archive.
/// The order is changed as in the system's apps: Edit, then the handles. A long press opens the menu of a note,
/// and dragging after it worked only now and then.
private struct PlaceView: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    @State private var mode = EditMode.inactive
    /// A list in which notes were moved kept its handles after Done: it is made again.
    @State private var moved = 0
    @State private var made = 0
    let place: Place

    private var editing: Bool { mode.isEditing }
    /// A locked folder that has not been opened yet.
    private var closed: Bool { lock.isLocked && stack.isLocked(place) }
    private var items: [Item] { closed ? [] : stack.items(in: place) }
    private var canReorder: Bool { stack.reorder(in: place) != nil && items.count > 1 }

    var body: some View {
        List {
            if place == .stack { Missing().listRowBackground(Color.clear) }
            ForEach(items) { item in
                NavigationLink(value: Stack.Screen.note(item.id)) { Row(item: item) }.modifier(NoteActions(item: item, menu: !editing))
            }
            .onMove(perform: closed ? nil : stack.reorder(in: place).map { reorder in { reorder($0, $1); moved += 1 } })
            .listRowBackground(Color.clear)
        }
        .scrollContentBackground(.hidden)
        .pageBackground()
        .id(made)
        .environment(\.editMode, $mode)
        .toolbar {
            if canReorder || editing {
                ToolbarItem(placement: .topBarLeading) {
                    if editing {
                        Button("Done", systemImage: "checkmark") { withAnimation { mode = .inactive } }.buttonStyle(.glassProminent)
                    } else {
                        Button("Edit") { withAnimation { mode = .active } }
                    }
                }
            }
        }
        .onChange(of: canReorder) { if !canReorder { mode = .inactive } }
        .onChange(of: editing) { if !editing { made = moved } }
        .listStyle(.plain)
        .overlay {
            if closed {
                LockView().task { await lock.unlock(byItself: true) }
            } else {
                EmptyList(place: place)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: stack.search(in: place))
    }
}

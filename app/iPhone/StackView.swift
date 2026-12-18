import SwiftUI

/// On a narrow screen, the list, and an open note in its place. On a wide one (an iPad, an unfolded iPhone Duo)
/// the list on the left and the open note on the right, as in the window of the Mac. Both show `Stack.path`,
/// so a note that is open stays open when the screen changes its width.
struct StackView: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    @Environment(\.scenePhase) private var phase
    @Environment(\.horizontalSizeClass) private var width
    @State private var composing = false
    @State private var cover = Cover()
    @State private var columns = NavigationSplitViewVisibility.all
    private let launcher = Launcher.shared

    private var isWide: Bool { width == .regular }

    var body: some View {
        @Bindable var stack = stack
        Group {
            if isWide {
                NavigationSplitView(columnVisibility: $columns) {
                    PlaceView(place: place, selection: selection)
                        .id(place)
                        .navigationTitle(place == .stack ? "OpenPile" : stack.name(of: place))
                        .navigationSplitViewColumnWidth(min: 300, ideal: 360, max: 460)
                        .toolbar { wideTools }
                } detail: {
                    if let id = selection.wrappedValue {
                        NoteView(id: id)
                    } else {
                        ContentUnavailableView("No note selected", systemImage: "square.stack.3d.up").pageBackground()
                    }
                }
                .navigationSplitViewStyle(.balanced)
                .onChange(of: stack.items(in: place).map(\.id)) { old, new in selectNext(old, new) }
            } else {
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
        }
        .background(SceneReader { cover.scene = $0 })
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

    /// The open note, on a wide screen.
    private var selection: Binding<String?> {
        Binding {
            if case .note(let id) = stack.path.last { id } else { nil }
        } set: { id in
            stack.path = (place == .stack ? [] : [.place(place)]) + (id.map { [.note($0)] } ?? [])
        }
    }

    /// When the open note leaves the list (deleted, moved), the next one takes its place, as on the Mac.
    private func selectNext(_ old: [String], _ new: [String]) {
        guard let selected = selection.wrappedValue, old.contains(selected), !new.contains(selected) else { return }
        // Still there, only not found by the search.
        if stack.item(selected)?.place == place { return }
        selection.wrappedValue = new.isEmpty ? nil : new[min(old.firstIndex(of: selected) ?? 0, new.count - 1)]
    }

    private func open(_ place: Place) { stack.path = place == .stack ? [] : [.place(place)] }

    private var newNote: some View {
        Button("New note", systemImage: "square.and.pencil") { composing = true }.keyboardShortcut("n")
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) { PlacesMenu(current: place, open: open) }
        DefaultToolbarItem(kind: .search, placement: .bottomBar)
        ToolbarSpacer(.flexible, placement: .bottomBar)
        ToolbarItem(placement: .bottomBar) { newNote }
    }

    @ToolbarContentBuilder private var wideTools: some ToolbarContent {
        ToolbarItemGroup(placement: .topBarTrailing) {
            PlacesMenu(current: place, open: open)
            newNote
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
    /// The open note, when it is shown beside the list.
    var selection: Binding<String?>?

    private var editing: Bool { mode.isEditing }
    /// A locked folder that has not been opened yet.
    private var closed: Bool { lock.isLocked && stack.isLocked(place) }
    private var items: [Item] { closed ? [] : stack.items(in: place) }
    private var canReorder: Bool { stack.reorder(in: place) != nil && items.count > 1 }

    var body: some View {
        Group {
            if let selection {
                // Not while the notes are put in order.
                List(selection: editing ? .constant(nil) : selection) { rows }
            } else {
                List { rows }
            }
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

    @ViewBuilder private var rows: some View {
        if place == .stack { Missing().listRowBackground(Color.clear) }
        ForEach(items) { item in
            Group {
                if selection != nil {
                    Row(item: item)
                } else {
                    NavigationLink(value: Stack.Screen.note(item.id)) { Row(item: item) }
                }
            }
            .tag(item.id)
            .modifier(NoteActions(item: item, menu: !editing))
            .listRowBackground(Selected(on: selection?.wrappedValue == item.id))
        }
        .onMove(perform: closed ? nil : stack.reorder(in: place).map { reorder in { reorder($0, $1); moved += 1 } })
    }
}

/// The row of the open note, beside it.
private struct Selected: View {
    let on: Bool

    var body: some View {
        if on { RoundedRectangle(cornerRadius: 12).fill(.tint.opacity(0.18)).padding(.horizontal, 8) } else { Color.clear }
    }
}

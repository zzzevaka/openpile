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
            if lock.isLocked {
                LockView()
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
        .onChange(of: launcher.newNote, initial: true) {
            guard launcher.newNote else { return }
            (composing, launcher.newNote) = (true, false)
        }
        // Here, so that a note that is being written stays when the others are locked.
        .sheet(isPresented: $composing) { ComposeView(place: place) }
        .modifier(FolderNaming())
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
        }
        .onChange(of: phase, initial: true) {
            switch phase {
            case .active:
                cover.hide()
                Task {
                    // A widget opens a new note a moment later, which needs none of the others.
                    try? await Task.sleep(for: .milliseconds(300))
                    if !composing, phase == .active { await lock.unlock(byItself: true) }
                }
            case .background: lock.lock()
            default: break
            }
            if phase != .active, lock.isOn { cover.show() }
        }
        .onChange(of: composing) { if !composing { Task { await lock.unlock(byItself: true) } } }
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
private struct PlaceView: View {
    @Environment(Stack.self) private var stack
    let place: Place

    var body: some View {
        List {
            if place == .stack { Missing() }
            ForEach(stack.items(in: place)) { item in
                NavigationLink(value: Stack.Screen.note(item.id)) { Row(item: item) }.modifier(NoteActions(item: item))
            }
            .onMove(perform: stack.reorder(in: place))
        }
        .listStyle(.plain)
        .overlay { EmptyList(place: place) }
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: stack.search(in: place))
    }
}

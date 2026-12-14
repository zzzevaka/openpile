import SwiftUI

struct StackView: View {
    @Environment(Stack.self) private var stack
    @State private var composing = false
    private let launcher = Launcher.shared

    var body: some View {
        @Bindable var stack = stack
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
        .onChange(of: launcher.newNote, initial: true) {
            guard launcher.newNote else { return }
            (composing, launcher.newNote) = (true, false)
        }
        .sheet(isPresented: $composing) { ComposeView(place: place) }
        .modifier(FolderNaming())
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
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

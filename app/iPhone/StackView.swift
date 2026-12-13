import SwiftUI

struct StackView: View {
    @Environment(Stack.self) private var stack
    @State private var composing = false
    private let launcher = Launcher.shared

    var body: some View {
        @Bindable var stack = stack
        NavigationStack(path: $stack.path) {
            PlaceView(place: .stack)
                .navigationTitle("Put On Stack")
                .navigationDestination(for: Stack.Screen.self) { screen in
                    switch screen {
                    case .note(let id): NoteView(id: id)
                    case .place(let place): PlaceView(place: place).navigationTitle(place.name)
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu("Other notes", systemImage: "folder") {
                            ForEach([Place.permanent, .archive], id: \.self) { place in
                                Button(place.name, systemImage: place.symbol) { stack.path.append(.place(place)) }
                            }
                        }
                    }
                    DefaultToolbarItem(kind: .search, placement: .bottomBar)
                    ToolbarSpacer(.flexible, placement: .bottomBar)
                    ToolbarItem(placement: .bottomBar) {
                        Button("New note", systemImage: "square.and.pencil") { composing = true }
                    }
                }
        }
        .onChange(of: launcher.newNote, initial: true) {
            guard launcher.newNote else { return }
            (composing, launcher.newNote) = (true, false)
        }
        .sheet(isPresented: $composing) { ComposeView() }
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
        }
    }
}

/// The stack, the permanent notes or the archive.
private struct PlaceView: View {
    @Environment(Stack.self) private var stack
    let place: Place

    var body: some View {
        List {
            if place == .stack { Missing() }
            ForEach(stack.items(in: place)) { item in
                NavigationLink(value: Stack.Screen.note(item.id)) { Row(item: item) }.modifier(NoteActions(item: item))
            }
        }
        .listStyle(.plain)
        .overlay { EmptyList(place: place) }
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: stack.search(in: place))
    }
}

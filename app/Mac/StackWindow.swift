import SwiftUI

/// The notes on the left, the open one on the right.
struct StackWindow: View {
    @Environment(Stack.self) private var stack
    @Environment(AppController.self) private var app
    @FocusState private var listed: Bool

    var body: some View {
        @Bindable var app = app
        let items = stack.items(in: app.place)
        NavigationSplitView {
            List(selection: $app.selected) {
                if app.place == .stack { Missing() }
                ForEach(items) { item in Row(item: item).modifier(NoteActions(item: item)) }
            }
            // Not the title of the open note, which a key would replace.
            .focused($listed)
            .onAppear { DispatchQueue.main.async { listed = true } }
            .onDeleteCommand { if let item = items.first(where: { $0.id == app.selected }) { stack.delete(item) } }
            .searchable(text: stack.search(in: app.place), placement: .sidebar)
            .overlay { EmptyList(place: app.place) }
            .navigationSplitViewColumnWidth(min: 260, ideal: 320, max: 460)
            .toolbar {
                Menu("Other notes", systemImage: app.place == .stack ? "folder" : app.place.symbol) {
                    Picker("Other notes", selection: $app.place) {
                        ForEach(Place.allCases, id: \.self) { Label($0.name, systemImage: $0.symbol).tag($0) }
                    }
                    .pickerStyle(.inline).labelsHidden()
                }
                .help("Stack, permanent notes, archive")
                Button("New note", systemImage: "square.and.pencil") { app.newNote() }.help("New note")
            }
        } detail: {
            if let id = app.selected {
                NoteView(id: id).id(id)
            } else {
                ContentUnavailableView("No note selected", systemImage: "square.stack.3d.up")
            }
        }
        .navigationTitle(app.place == .stack ? "Put On Stack" : app.place.name)
        .onChange(of: items.map(\.id), initial: true) { old, new in select(old, new) }
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
        }
        .frame(minWidth: 760, minHeight: 440)
    }

    /// When the open note leaves the list, the next one takes its place.
    private func select(_ old: [String], _ new: [String]) {
        guard let selected = app.selected else { return app.selected = new.first }
        // Still there, only not found by the search.
        if new.contains(selected) || stack.item(selected)?.place == app.place { return }
        app.selected = new.isEmpty ? nil : new[min(old.firstIndex(of: selected) ?? 0, new.count - 1)]
    }
}

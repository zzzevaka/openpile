import SwiftUI

/// The window of the stack. Locked folders lock again when it is closed and when the Mac is left alone.
struct LockedWindow: View {
    @Environment(Lock.self) private var lock
    @Environment(AppController.self) private var app

    var body: some View {
        StackWindow()
        .background(OnThisDesktop { app.window = $0 })
        .onDisappear { lock.lock() }
        .onReceive(DistributedNotificationCenter.default().publisher(for: .init("com.apple.screenIsLocked"))) { _ in lock.lock() }
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.willSleepNotification)) { _ in lock.lock() }
    }
}

/// The window comes to the desktop where the user is, instead of taking the user to the one where it was left.
struct OnThisDesktop: NSViewRepresentable {
    var found: (NSWindow) -> Void = { _ in }

    final class Marker: NSView {
        var found: (NSWindow) -> Void = { _ in }

        override func viewDidMoveToWindow() {
            guard let window else { return }
            window.collectionBehavior.insert(.moveToActiveSpace)
            found(window)
        }
    }

    func makeNSView(context _: Context) -> Marker {
        let marker = Marker()
        marker.found = found
        return marker
    }

    func updateNSView(_: Marker, context _: Context) {}
}

/// The notes on the left, the open one on the right. In a narrow window the open one takes the place of
/// the list, as on the iPhone.
struct StackWindow: View {
    @Environment(Stack.self) private var stack
    @Environment(AppController.self) private var app
    @Environment(Lock.self) private var lock
    @FocusState private var listed: Bool
    @State private var isNarrow = false

    /// A locked folder that has not been opened yet.
    /// The place whose notes the list shows. It follows `app.place` a moment later, see `switchPlace`.
    @State private var shown: Place?
    @State private var fading = false
    private var listPlace: Place { shown ?? app.place }
    private var closed: Bool { lock.isLocked && stack.isLocked(listPlace) }
    private var items: [Item] { closed ? [] : stack.items(in: listPlace) }

    var body: some View {
        @Bindable var app = app
        Group {
            if isNarrow {
                NavigationStack(path: $app.path) {
                    list
                        .searchable(text: stack.search(in: app.place), placement: .toolbar)
                        .navigationDestination(for: String.self) { id in
                            NoteView(id: id)
                                .navigationBarBackButtonHidden()
                                .toolbar {
                                    ToolbarItem(placement: .navigation) {
                                        Button("Back", systemImage: "chevron.backward") { app.path = [] }.keyboardShortcut("[").help("Back")
                                    }
                                    ToolbarSpacer(.flexible)
                                }
                        }
                }
            } else {
                NavigationSplitView {
                    list
                        .searchable(text: stack.search(in: app.place), placement: .sidebar)
                        .navigationSplitViewColumnWidth(min: 260, ideal: 320, max: 460)
                } detail: {
                    Group {
                        if let id = app.selected {
                            NoteView(id: id)
                        } else {
                            ContentUnavailableView("No note selected", systemImage: "square.stack.3d.up")
                        }
                    }
                    .toolbar { title }
                }
            }
        }
        // Still the name of the window for the system.
        .navigationTitle(app.place == .stack ? "OpenPile" : stack.name(of: app.place))
        .toolbar(removing: .title)
        .onChange(of: items.map(\.id), initial: true) { old, new in select(old, new) }
        .onChange(of: app.place) { switchPlace() }
        .onChange(of: isNarrow) {
            if isNarrow { return app.selected = app.path.last }
            app.selected = app.path.last ?? app.selected ?? items.first?.id
            app.path = []
        }
        .onChange(of: app.path) {
            guard isNarrow, app.path.isEmpty else { return }
            app.selected = nil
            focusList()
        }
        // What a notification has opened stays open in a narrow window, until another note is chosen.
        .onChange(of: app.selected) { if !isNarrow, app.path.last != app.selected { app.path = [] } }
        .alert("Error", isPresented: .init(get: { stack.error != nil }, set: { if !$0 { stack.error = nil } })) {} message: {
            Text(stack.error ?? "")
        }
        .modifier(FolderNaming())
        .onAppear { app.windowIsOpen = true }
        .onDisappear { app.windowIsOpen = false }
        .frame(minWidth: 400, maxWidth: .infinity, minHeight: 440, maxHeight: .infinity)
        .onGeometryChange(for: Bool.self) { $0.size.width < 680 } action: { isNarrow = $0 }
    }

    private var list: some View {
        List(selection: Binding { app.selected } set: { choose($0) }) {
            if listPlace == .stack { Missing() }
            ForEach(items) { item in Row(item: item).modifier(NoteActions(item: item)) }
                .onMove(perform: closed ? nil : stack.reorder(in: listPlace))
        }
        .opacity(fading ? 0.4 : 1)
        // Not the title of the open note, which a key would replace.
        .focused($listed)
        .onAppear { focusList() }
        .onDeleteCommand { if let item = items.first(where: { $0.id == app.selected }) { stack.delete(item) } }
        .onKeyPress(.return) {
            guard isNarrow, let id = app.selected else { return .ignored }
            app.path = [id]
            return .handled
        }
        .overlay {
            if closed {
                LockView().task { await lock.unlock(byItself: true) }
            } else {
                EmptyList(place: listPlace)
            }
        }
        .toolbar {
            if isNarrow { title }
            ToolbarItemGroup {
                PlacesMenu(current: app.place) { app.place = $0 }
                Button("New note", systemImage: "square.and.pencil") { app.newNote() }.help("New note")
            }
        }
    }

    /// The icon of the app, in a folder with its name.
    @ToolbarContentBuilder private var title: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            HStack(spacing: 6) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 28, height: 28)
                if app.place != .stack { Text(stack.name(of: app.place)).font(.headline).lineLimit(1).frame(maxWidth: isNarrow ? 84 : 240, alignment: .leading) }
            }
            .accessibilityElement().accessibilityLabel(app.place == .stack ? "OpenPile" : stack.name(of: app.place))
        }
        .sharedBackgroundVisibility(.hidden)
        ToolbarSpacer(.flexible)
    }

    /// Making the list of another place takes a moment that the eye notices. The name on top changes at once and the
    /// list fades a little, so the click is answered; then the new list fades in. The fading runs while the list is made.
    private func switchPlace() {
        withAnimation(.easeOut(duration: 0.1)) { fading = true }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(30)) // a frame or two of the fading first
            shown = app.place
            withAnimation(.easeIn(duration: 0.15)) { fading = false }
        }
    }

    private func focusList() { DispatchQueue.main.async { listed = true } }

    /// In a narrow window a click opens the note. The arrow keys only go through the list, Return opens.
    private func choose(_ id: String?) {
        app.selected = id
        if isNarrow, let id, NSApp.currentEvent?.type != .keyDown { app.path = [id] }
    }

    /// When the open note leaves the list, the next one takes its place.
    private func select(_ old: [String], _ new: [String]) {
        guard !isNarrow else { return }
        guard let selected = app.selected else { return app.selected = new.first }
        // Still there, only not found by the search.
        if new.contains(selected) || stack.item(selected)?.place == listPlace { return }
        app.selected = new.isEmpty ? nil : new[min(old.firstIndex(of: selected) ?? 0, new.count - 1)]
    }
}

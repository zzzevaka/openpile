import SwiftUI

/// An open note.
struct NoteView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var reminding = false

    var body: some View {
        if let item = Place.allCases.lazy.flatMap(stack.items).first(where: { $0.id == id }) ?? stack.item(id) {
            content(item)
        } else {
            ContentUnavailableView("Deleted", systemImage: "trash")
        }
    }

    private func content(_ item: Item) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                EditableField(placeholder: item.shownTitle, saved: item.title) { if !$0.isEmpty { stack.set("title", of: item, to: $0) } }
                    .font(.title2.bold())
                if let missing = item.missing {
                    Text("\(Image(systemName: "exclamationmark.circle")) \(missing)").font(.subheadline).foregroundStyle(.orange)
                }
                if item.jobStatus == "failed", item.missing == nil {
                    Text(item.failure).font(.subheadline).foregroundStyle(.red)
                    Button("Try again") { stack.processAgain(item) }.buttonStyle(.bordered)
                }
                if let reminder = item.reminder, item.place != .archive {
                    Button(reminder.label, systemImage: "bell") { reminding = true }
                }
                EditableField(placeholder: item.isProcessing ? "…" : String(localized: "Text"), saved: item.text, lines: true) { stack.set("text", of: item, to: $0) }
                Tags(item: item)
                Attachments(item: item)
            }
            .padding(Self.margin)
            .frame(maxWidth: 720, alignment: .leading).frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollDismissesKeyboard(.interactively)
        .inlineTitle()
        .toolbar {
            // The archive does not remind.
            if item.place != .archive { Button("Remind me", systemImage: "bell") { reminding = true } }
            PicturePicker { stack.addPictures($0, to: item) } label: { Label("Add pictures", systemImage: "photo.badge.plus") }
            Menu("More", systemImage: "ellipsis") {
                ShareLink(item: item.markdown)
                MoveButtons(item: item) { dismiss() }
                Divider()
                Button("Delete", systemImage: "trash", role: .destructive) {
                    stack.delete(item)
                    dismiss()
                }
            }
            .menuIndicator(.hidden)
        }
        .sheet(isPresented: $reminding) { ReminderView(item: item) }
    }

    #if os(macOS)
    private static let margin: CGFloat = 24
    #else
    private static let margin: CGFloat = 16
    #endif
}

extension Place {
    var name: LocalizedStringKey {
        switch self {
        case .stack: "Stack"
        case .permanent: "Permanent"
        case .archive: "Archive"
        }
    }

    var symbol: String {
        switch self {
        case .stack: "square.stack.3d.up"
        case .permanent: "pin"
        case .archive: "archivebox"
        }
    }
}

struct MoveButton: View {
    @Environment(Stack.self) private var stack
    let item: Item
    let place: Place
    var done: () -> Void = {}

    var body: some View {
        Button(label, systemImage: place.symbol) {
            withAnimation { stack.move(item, to: place) }
            done()
        }
    }

    private var label: LocalizedStringKey {
        switch place {
        case .stack: "Move to Stack"
        case .permanent: "Make permanent"
        case .archive: "Move to Archive"
        }
    }
}

/// To the places where the note is not.
struct MoveButtons: View {
    let item: Item
    var done: () -> Void = {}

    var body: some View {
        ForEach(Place.allCases.filter { $0 != item.place }, id: \.self) { MoveButton(item: item, place: $0, done: done) }
    }
}

/// Swipe to the left to delete, to the right to archive, or to bring back what is not on the stack.
struct NoteActions: ViewModifier {
    @Environment(Stack.self) private var stack
    let item: Item

    func body(content: Content) -> some View {
        content
            .swipeActions(edge: .trailing) { delete }
            .swipeActions(edge: .leading) { MoveButton(item: item, place: item.place == .stack ? .archive : .stack).tint(.indigo) }
            .contextMenu {
                MoveButtons(item: item)
                Divider()
                delete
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
            ContentUnavailableView("Empty", systemImage: place.symbol, description: hint)
        }
    }

    private var hint: Text? {
        switch place {
        case .stack: nil
        case .permanent: Text("Notes to keep for good. Put them here from the menu of a note.")
        case .archive: Text("Swipe a note to the right to put it here.")
        }
    }
}

extension Item {
    var markdown: String {
        ["# \(shownTitle)", preview, tags.map { "#\($0.name)" }.joined(separator: " ")]
            .filter { !$0.isEmpty }.joined(separator: "\n\n")
    }
}

/// Saves when the editing ends. A card that arrives meanwhile does not replace what is typed.
struct EditableField: View {
    let placeholder: String
    let saved: String
    /// Return begins a new line.
    var lines = false
    let save: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        field
            .focused($focused)
            .onChange(of: saved, initial: true) { if !focused { text = saved } }
            .onChange(of: focused) { commit() }
            .onDisappear { commit() }
    }

    @ViewBuilder private var field: some View {
        #if os(macOS)
        if lines {
            // In a text field, Return would end the editing. The editor takes the size of the same text below it.
            Text(text.isEmpty ? placeholder : text.hasSuffix("\n") ? text + " " : text)
                .foregroundStyle(text.isEmpty ? AnyShapeStyle(.tertiary) : AnyShapeStyle(.clear))
                .accessibilityHidden(true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .overlay {
                    TextEditor(text: $text).scrollDisabled(true).scrollContentBackground(.hidden)
                        .padding(.horizontal, -5) // its own margin
                }
                .font(.body)
        } else {
            TextField(placeholder, text: $text, axis: .vertical).textFieldStyle(.plain)
        }
        #else
        TextField(placeholder, text: $text, axis: .vertical)
        #endif
    }

    private func commit() {
        let new = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if new != saved { save(new) }
    }
}

struct Tags: View {
    @Environment(Stack.self) private var stack
    let item: Item
    @State private var new = ""

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack {
                ForEach(item.tags) { tag in
                    Button { stack.removeTag(tag, from: item) } label: {
                        HStack(spacing: 4) {
                            Text(tag.name)
                            Image(systemName: "xmark").imageScale(.small)
                        }
                    }
                    .accessibilityLabel("Remove tag \(tag.name)")
                }
                ForEach(item.suggestedTags, id: \.self) { name in
                    Button("+ \(name)") { stack.addTag(name, to: item) }.tint(.accentColor)
                }
                TextField("+ tag", text: $new)
                    .frame(minWidth: 80)
                    .lowercaseInput().textFieldStyle(.plain)
                    .onSubmit {
                        if !new.trimmingCharacters(in: .whitespaces).isEmpty { stack.addTag(new, to: item) }
                        new = ""
                    }
            }
            .buttonStyle(.bordered).buttonBorderShape(.capsule).controlSize(.small).tint(.secondary)
        }
        .scrollClipDisabled()
    }
}

import SwiftUI

/// An open note.
struct NoteView: View {
    @Environment(Stack.self) private var stack
    @Environment(Lock.self) private var lock
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var reminding = false
    @State private var scrolled = ScrollPosition(edge: .top)

    var body: some View {
        if let item = stack.places.lazy.flatMap(stack.items).first(where: { $0.id == id }) ?? stack.item(id) {
            if lock.keepsClosed(item.place, of: stack) {
                LockView()
            } else {
                content(item)
            }
        } else {
            ContentUnavailableView("Deleted", systemImage: "trash")
        }
    }

    private func content(_ item: Item) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                EditableField(placeholder: item.shownTitle, saved: item.title) { if !$0.isEmpty { stack.set(.title, of: item, to: $0) } }
                    .font(.title2.bold())
                if let missing = item.missing {
                    Text("\(Image(systemName: "exclamationmark.circle")) \(missing)").font(.subheadline).foregroundStyle(.orange)
                }
                if item.jobStatus == .failed, item.missing == nil {
                    Text(item.failure).font(.subheadline).foregroundStyle(.red)
                    Button("Try again") { stack.processAgain(item) }.buttonStyle(.bordered)
                }
                if let reminder = item.reminder, item.place != .archive {
                    Button(reminder.label, systemImage: "bell") { reminding = true }
                }
                EditableField(placeholder: item.isProcessing ? "…" : String(localized: "Text"), saved: item.text, lines: true) { stack.set(.text, of: item, to: $0) }
                Tags(item: item)
                Attachments(item: item)
                Comments(item: item)
            }
            .padding(Self.margin)
            .frame(maxWidth: 720, alignment: .leading).frame(maxWidth: .infinity, alignment: .leading)
            // Another note gets fields of its own. The scroll view stays: making it again took a noticeable moment.
            .id(item.id)
        }
        .scrollPosition($scrolled)
        .onChange(of: item.id) { scrolled.scrollTo(edge: .top) }
        .scrollDismissesKeyboard(.interactively)
        .pageBackground()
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
            .onReceive(leaving) { _ in commit() }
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
    @Environment(Lock.self) private var lock
    let item: Item
    @State private var new = ""

    var body: some View {
        // Locked folders, as long as they are not open, do not show their tags either.
        let completions = stack.tags(completing: new, for: item, hidingLocked: lock.isLocked)
        VStack(alignment: .leading, spacing: 8) {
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
                        .lowercaseInput().autocorrectionDisabled().textFieldStyle(.plain)
                        .onSubmit { add(new) }
                }
            }
            .scrollClipDisabled()
            // The tags in use, below: at the end of the row they could be out of sight.
            if !completions.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(completions, id: \.self) { name in
                            Button(name) { add(name) }.tint(.accentColor)
                        }
                    }
                }
                .scrollClipDisabled()
            }
        }
        .buttonStyle(.bordered).buttonBorderShape(.capsule).controlSize(.small).tint(.secondary)
    }

    private func add(_ name: String) {
        if !name.trimmingCharacters(in: .whitespaces).isEmpty { stack.addTag(name, to: item) }
        new = ""
    }
}

/// What the user and agents have said about the note, in small type, and a field for one more.
struct Comments: View {
    @Environment(Stack.self) private var stack
    let item: Item
    @State private var new = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(item.comments) { comment in
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(comment.author ?? String(localized: "Me")) · \(comment.createdAt.formatted(.dateTime.month(.abbreviated).day().hour().minute()))")
                        .font(.caption).foregroundStyle(.secondary)
                    Text(comment.text).font(.subheadline)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
                .contextMenu {
                    Button("Copy text", systemImage: "doc.on.doc") { Pasteboard.copy(comment.text) }
                    Button("Delete comment", systemImage: "trash", role: .destructive) { stack.delete(comment) }
                }
            }
            TextField("Comment", text: $new, axis: .vertical)
                .font(.subheadline).textFieldStyle(.plain)
                .submitLabel(.send)
                .onSubmit(add)
                // Return sends: a field of several lines might start a new one instead.
                .onChange(of: new) { if new.hasSuffix("\n") { add() } }
        }
        .padding(.top, item.comments.isEmpty ? 0 : 6)
    }

    private func add() {
        if !new.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { stack.addComment(new, to: item) }
        new = ""
    }
}

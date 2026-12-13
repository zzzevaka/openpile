import PhotosUI
import SwiftUI

struct DetailView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var reminding = false
    @State private var picked: [PhotosPickerItem] = []

    var body: some View {
        if let item = (stack.items + stack.archive).first(where: { $0.id == id }) ?? stack.item(id) {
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
                if let reminder = item.reminder, !item.archived {
                    Button(reminder.label, systemImage: "bell") { reminding = true }
                }
                EditableField(placeholder: item.isProcessing ? "…" : "Text", saved: item.text) { stack.set("text", of: item, to: $0) }
                Tags(item: item)
                Attachments(item: item)
            }
            .padding()
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            // The archive does not remind.
            if !item.archived { Button("Remind me", systemImage: "bell") { reminding = true } }
            PhotosPicker(selection: $picked, matching: .images) { Label("Add pictures", systemImage: "photo.badge.plus") }
            ShareLink(item: item.markdown)
            ArchiveButton(item: item) { dismiss() }
            Button("Delete", systemImage: "trash", role: .destructive) {
                stack.delete(item)
                dismiss()
            }
        }
        .sheet(isPresented: $reminding) { ReminderView(item: item) }
        .onChange(of: picked) {
            guard !picked.isEmpty else { return }
            let new = picked
            picked = []
            Task { stack.addPictures(await new.pictures(), to: item) }
        }
    }

}

extension [PhotosPickerItem] {
    func pictures() async -> [Data] {
        var all: [Data] = []
        for item in self { if let data = try? await item.loadTransferable(type: Data.self) { all.append(data) } }
        return all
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
    let save: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField(placeholder, text: $text, axis: .vertical)
            .focused($focused)
            .onChange(of: saved, initial: true) { if !focused { text = saved } }
            .onChange(of: focused) { commit() }
            .onDisappear { commit() }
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
                    .textInputAutocapitalization(.never)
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

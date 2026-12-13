import AVFoundation
import PhotosUI
import SwiftUI

struct DetailView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var reminding = false
    @State private var picked: [PhotosPickerItem] = []

    var body: some View {
        // Not from the list: a search may have filtered it out.
        if let item = stack.items.first(where: { $0.id == id }) ?? (try? stack.core.ask("get", ["id": id], as: Item.self)) ?? nil {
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
                if let reminder = item.reminder {
                    Button(reminder.label, systemImage: "bell") { reminding = true }
                }
                EditableField(placeholder: item.isProcessing ? "…" : "Text", saved: item.text) { stack.set("text", of: item, to: $0) }
                Tags(item: item)
                ForEach(item.attachments) { AttachmentView(attachment: $0, item: item) }
            }
            .padding()
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Button("Remind me", systemImage: "bell") { reminding = true }
            PhotosPicker(selection: $picked, matching: .images) { Label("Add pictures", systemImage: "photo.badge.plus") }
            ShareLink(item: item.markdown)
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

/// A picture, a recording or the original text, with the words in it folded away.
private struct AttachmentView: View {
    @Environment(Stack.self) private var stack
    let attachment: Attachment
    let item: Item

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let url = stack.url(of: attachment) {
                switch attachment.kind {
                case .image:
                    if let image = UIImage(contentsOfFile: url.path(percentEncoded: false)) {
                        Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                            .overlay(alignment: .topTrailing) { more.foregroundStyle(.white, .black.opacity(0.5)).padding(8) }
                    }
                case .audio:
                    HStack(spacing: 12) {
                        Player(file: url)
                        more.foregroundStyle(.secondary)
                    }
                case .original: EmptyView()
                }
            }
            if let text = attachment.text, !text.isEmpty, text != item.text {
                DisclosureGroup(label) {
                    Text(text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                }
                .font(.subheadline)
            }
        }
    }

    private var label: LocalizedStringKey {
        switch attachment.kind {
        case .image: "Text from the picture"
        case .audio: "What was said"
        case .original: "Original text"
        }
    }

    private var more: some View {
        Menu("More", systemImage: "ellipsis.circle.fill") {
            Button(attachment.kind == .audio ? "Delete recording" : "Delete picture", systemImage: "trash", role: .destructive) { stack.remove(attachment) }
        }
        .labelStyle(.iconOnly).font(.title2)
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

struct Player: View {
    let file: URL
    @State private var player: AVAudioPlayer?

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.1)) { _ in
            HStack(spacing: 12) {
                Button(player?.isPlaying == true ? "Pause" : "Play", systemImage: player?.isPlaying == true ? "pause.fill" : "play.fill") { toggle() }
                    .labelStyle(.iconOnly).font(.title2)
                ProgressView(value: player.map { min($0.currentTime / max($0.duration, 0.1), 1) } ?? 0)
                Text(Duration.seconds(player?.duration ?? 0), format: .time(pattern: .minuteSecond)).monospacedDigit().foregroundStyle(.secondary)
            }
        }
        .onAppear { player = try? AVAudioPlayer(contentsOf: file) }
        .onDisappear { player?.stop() }
    }

    private func toggle() {
        guard let player else { return }
        if player.isPlaying { return player.pause() }
        try? AVAudioSession.sharedInstance().setCategory(.playback)
        player.play()
    }
}

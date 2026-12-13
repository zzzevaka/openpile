import AVFoundation
import PhotosUI
import SwiftUI

struct DetailView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var reminding = false
    @State private var picked: PhotosPickerItem?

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
                EditableField(placeholder: item.isProcessing ? "…" : "Description", saved: item.description) {
                    stack.set("description", of: item, to: $0)
                }
                Tags(item: item)
                original(item)
                if let transcript = item.transcript, !transcript.isEmpty { Text(transcript).textSelection(.enabled) }
                if let text = item.imageText, !text.isEmpty {
                    DisclosureGroup("Text from the screenshot") {
                        Text(text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
                    }
                }
            }
            .padding()
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Button("Remind me", systemImage: "bell") { reminding = true }
            if item.kind == .text {
                PhotosPicker(selection: $picked, matching: .images) { Label("Add picture", systemImage: "photo.badge.plus") }
            }
            ShareLink(item: item.markdown)
            Button("Delete", systemImage: "trash", role: .destructive) {
                stack.delete(item)
                dismiss()
            }
        }
        .sheet(isPresented: $reminding) { ReminderView(item: item) }
        .onChange(of: picked) {
            guard let picked else { return }
            self.picked = nil
            Task { if let data = try? await picked.loadTransferable(type: Data.self) { stack.addPicture(data, to: item) } }
        }
    }

    @ViewBuilder private func original(_ item: Item) -> some View {
        if let text = item.contentText { Text(text).textSelection(.enabled) }
        if let url = stack.url(of: item) {
            switch item.kind {
            case .screenshot:
                if let image = UIImage(contentsOfFile: url.path(percentEncoded: false)) {
                    Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                }
            case .audio: Player(file: url)
            case .text: EmptyView()
            }
        }
    }
}

extension Item {
    var markdown: String {
        ["# \(shownTitle)", description, contentText, transcript, tags.map { "#\($0.name)" }.joined(separator: " ")]
            .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n\n")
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

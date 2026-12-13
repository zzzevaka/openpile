import SwiftUI

struct StackView: View {
    @Environment(Stack.self) private var stack
    @State private var composing = false
    private let launcher = Launcher.shared


    var body: some View {
        @Bindable var stack = stack
        NavigationStack(path: $stack.path) {
            List {
                Missing()
                ForEach(stack.items) { item in
                    NavigationLink(value: item.id) { Row(item: item) }
                        .swipeActions {
                            Button("Delete", systemImage: "trash", role: .destructive) { stack.delete(item) }
                        }
                }
            }
            .listStyle(.plain)
            .overlay {
                if stack.items.isEmpty {
                    if stack.query.isEmpty { ContentUnavailableView("Empty", systemImage: "square.stack.3d.up") } else { ContentUnavailableView.search }
                }
            }
            .navigationTitle("Put On Stack")
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(for: String.self) { DetailView(id: $0) }
            .searchable(text: $stack.query)
            .toolbar {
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

struct Row: View {
    @Environment(Stack.self) private var stack
    let item: Item

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Thumbnail(item: item)
            VStack(alignment: .leading, spacing: 4) {
                Text(item.shownTitle).fontWeight(.medium).lineLimit(2)
                if item.isProcessing {
                    Text(item.jobStatus == "pending" ? "Queued…" : item.attachments.contains { $0.kind == .audio && $0.text == nil } ? "Transcribing…" : "Processing…")
                        .font(.subheadline).foregroundStyle(.secondary)
                } else if let missing = item.missing {
                    Text("\(Image(systemName: "exclamationmark.circle")) \(missing)").font(.subheadline).foregroundStyle(.orange)
                } else if item.jobStatus == "failed" {
                    Text(item.failure).font(.subheadline).foregroundStyle(.red).lineLimit(2)
                } else if !item.preview.isEmpty {
                    Text(item.preview).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                }
                HStack(spacing: 6) {
                    ForEach(item.tags) { tag in
                        Text(tag.name).padding(.horizontal, 7).padding(.vertical, 2).background(.quaternary, in: .capsule)
                    }
                    Text(item.date, format: .dateTime.month(.abbreviated).day().hour().minute())
                    if let reminder = item.reminder, reminder.nextAt != nil {
                        Text("\(Image(systemName: "bell")) \(reminder.label)")
                    }
                }
                .font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(.vertical, 2)
    }
}

struct Thumbnail: View {
    @Environment(Stack.self) private var stack
    let item: Item
    @State private var image: UIImage?

    private var picture: Attachment? { item.attachments.first { $0.kind == .image } }

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Image(systemName: item.has(.image) ? "photo" : item.has(.audio) ? "mic" : "textformat")
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: 44, height: 44)
        .background(.quinary)
        .clipShape(.rect(cornerRadius: 8))
        .accessibilityHidden(true)
        .task(id: picture) {
            guard let url = picture.flatMap(stack.url) else { return image = nil }
            image = await UIImage(contentsOfFile: url.path(percentEncoded: false))?.byPreparingThumbnail(ofSize: CGSize(width: 132, height: 132 * 2))
        }
    }
}

extension Item {
    var shownTitle: String {
        if !title.isEmpty { return title }
        return has(.image) ? "Picture" : has(.audio) ? "Audio" : "Text"
    }

    func has(_ kind: AttachmentKind) -> Bool { attachments.contains { $0.kind == kind } }

    var failure: String {
        jobError == "interrupted"
            ? "The iPhone ended the app 3 times during this note, probably for lack of memory"
            : "Processing failed: \(jobError ?? "")"
    }

    /// What the note is waiting for. `Missing` says what to do about it.
    var missing: String? {
        jobStatus == "failed" && jobError == Processor.modelMissing ? "No card yet: Apple Intelligence is not available" : nil
    }
}

extension Reminder {
    var label: String {
        guard let nextAt else { return "Reminded \(Self.text(Stack.local.date(from: start) ?? .now))" }
        let time = Self.text(Date(ms: nextAt))
        guard let r = `repeat` else { return time }
        return time + (r.every == 1 ? " · every \(r.unit.rawValue)" : " · every \(r.every) \(r.unit.rawValue)s")
    }

    private static func text(_ date: Date) -> String {
        date.formatted(.dateTime.month(.abbreviated).day().hour().minute())
    }
}

import SwiftUI

struct StackView: View {
    @Environment(Stack.self) private var stack
    @State private var sheet: Sheet?
    private let launcher = Launcher.shared

    enum Sheet: Hashable, Identifiable {
        case compose(Launch), settings
        var id: Self { self }
    }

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
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Settings", systemImage: "gearshape") { sheet = .settings }
                }
                DefaultToolbarItem(kind: .search, placement: .bottomBar)
                ToolbarSpacer(.flexible, placement: .bottomBar)
                ToolbarItemGroup(placement: .bottomBar) {
                    Button("Picture", systemImage: "photo") { sheet = .compose(.picture) }
                    Button("Dictate", systemImage: "mic") { sheet = .compose(.voice) }
                    Button("New note", systemImage: "square.and.pencil") { sheet = .compose(.note) }
                }
            }
        }
        .onChange(of: launcher.pending, initial: true) {
            guard let pending = launcher.pending else { return }
            sheet = .compose(pending)
            launcher.pending = nil
        }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .compose(let start): ComposeView(start: start)
            case .settings: SettingsView()
            }
        }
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
                    Text(item.jobStatus == "pending" ? "Queued…" : item.kind == .audio ? "Transcribing…" : "Processing…")
                        .font(.subheadline).foregroundStyle(.secondary)
                } else if let missing = item.missing {
                    Text("\(Image(systemName: "exclamationmark.circle")) \(missing)").font(.subheadline).foregroundStyle(.orange)
                } else if item.jobStatus == "failed" {
                    Text(item.failure).font(.subheadline).foregroundStyle(.red).lineLimit(2)
                } else if !item.description.isEmpty {
                    Text(item.description).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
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

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Image(systemName: item.kind == .audio ? "mic" : item.kind == .screenshot ? "photo" : "textformat")
                    .foregroundStyle(.secondary)
            }
        }
        .frame(width: 44, height: 44)
        .background(.quinary)
        .clipShape(.rect(cornerRadius: 8))
        .accessibilityHidden(true)
        .task(id: item.id) {
            guard item.kind == .screenshot, let url = stack.url(of: item) else { return }
            image = await UIImage(contentsOfFile: url.path(percentEncoded: false))?.byPreparingThumbnail(ofSize: CGSize(width: 132, height: 132 * 2))
        }
    }
}

extension Item {
    var shownTitle: String {
        if !title.isEmpty { return title }
        let words = (transcript ?? "").split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if !words.isEmpty { return String(words.prefix(60)) }
        return kind == .audio ? "Audio" : kind == .screenshot ? "Screenshot" : "Text"
    }

    var failure: String {
        jobError == "interrupted"
            ? "The iPhone ended the app 3 times during this note, probably for lack of memory"
            : "Processing failed: \(jobError ?? "")"
    }

    /// A note in Russian that shows only its own words.
    var lacksRussianCard: Bool {
        guard jobStatus == "completed", titleSource == "placeholder" else { return false }
        let letters = (transcript ?? contentText ?? imageText ?? "").unicodeScalars.filter(\.properties.isAlphabetic)
        return letters.count { (0x400...0x52F).contains($0.value) } * 2 > letters.count
    }

    /// What the note is waiting for. `Missing` says what to do about it.
    var missing: String? {
        guard jobStatus == "failed" else { return nil }
        switch jobError {
        case Processor.speechMissing: return "Not transcribed yet: speech recognition is not downloaded"
        case Processor.modelMissing: return "No card yet: Apple Intelligence is not available"
        default: return nil
        }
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

import SwiftUI

/// A note in a list.
struct Row: View {
    @Environment(Stack.self) private var stack
    let item: Item

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Thumbnail(item: item)
            VStack(alignment: .leading, spacing: 4) {
                Text(item.shownTitle).fontWeight(.medium).lineLimit(2)
                if item.isProcessing {
                    Text(item.work)
                        .font(.subheadline).foregroundStyle(.secondary)
                } else if let missing = item.missing {
                    Text("\(Image(systemName: "exclamationmark.circle")) \(missing)").font(.subheadline).foregroundStyle(.orange)
                } else if item.jobStatus == .failed {
                    Text(item.failure).font(.subheadline).foregroundStyle(.red).lineLimit(2)
                }
                HStack(spacing: 6) {
                    ForEach(item.tags) { tag in
                        Text(tag.name).padding(.horizontal, 7).padding(.vertical, 2).background(.quaternary, in: .capsule)
                    }
                    Text(item.createdAt, format: .dateTime.month(.abbreviated).day().hour().minute())
                    if let reminder = item.reminder, reminder.nextAt != nil, item.place != .archive {
                        Image(systemName: "bell").accessibilityLabel(reminder.label)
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
    @State private var image: CGImage?

    private var picture: Attachment? { item.attachments.first { $0.kind == .image } }

    var body: some View {
        Group {
            // Shown before: no wait for the task.
            if let image = image ?? Pictures.loaded(picture.flatMap(stack.url), pixels: 264) {
                Image(decorative: image, scale: 1).resizable().scaledToFill()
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
            image = await Pictures.load(url, pixels: 264)
        }
    }
}

extension Item {
    var shownTitle: String {
        if !title.isEmpty { return title }
        return has(.image) ? String(localized: "Picture") : has(.audio) ? String(localized: "Audio") : String(localized: "Text")
    }

    func has(_ kind: AttachmentKind) -> Bool { attachments.contains { $0.kind == kind } }

    var work: LocalizedStringKey {
        if jobStatus == .pending { return "Queued…" }
        return attachments.contains { $0.kind == .audio && $0.text == nil } ? "Transcribing…" : "Processing…"
    }

    var failure: String {
        jobError == "interrupted"
            ? String(localized: "The system ended the app 3 times during this note, probably for lack of memory")
            : String(localized: "Processing failed: \(jobError ?? "")")
    }

    /// What the note is waiting for. `Missing` says what to do about it.
    var missing: String? {
        jobStatus == .failed && jobError == Processor.modelMissing ? String(localized: "No card yet: Apple Intelligence is not available") : nil
    }
}

extension Reminder {
    var label: String {
        guard let nextAt else { return String(localized: "Reminded \(Self.text(LocalTime(start)?.moment(in: .current) ?? .now))") }
        let time = Self.text(nextAt)
        guard let r = `repeat` else { return time }
        let again = switch r.unit {
        case .minute: String(localized: "every \(r.every) minutes")
        case .hour: String(localized: "every \(r.every) hours")
        case .day: String(localized: "every \(r.every) days")
        case .week: String(localized: "every \(r.every) weeks")
        case .month: String(localized: "every \(r.every) months")
        case .year: String(localized: "every \(r.every) years")
        }
        return "\(time) · \(again)"
    }

    private static func text(_ date: Date) -> String {
        date.formatted(.dateTime.month(.abbreviated).day().hour().minute())
    }
}

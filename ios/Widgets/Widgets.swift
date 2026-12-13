import AppIntents
import SwiftUI
import WidgetKit

@main
struct Widgets: WidgetBundle {
    var body: some Widget {
        CaptureWidget()
        NoteWidget()
        VoiceWidget()
        NoteControl()
        VoiceControl()
    }
}

struct Now: TimelineProvider {
    struct Entry: TimelineEntry { let date = Date.now }
    func placeholder(in _: Context) -> Entry { Entry() }
    func getSnapshot(in _: Context, completion: @escaping @Sendable (Entry) -> Void) { completion(Entry()) }
    func getTimeline(in _: Context, completion: @escaping @Sendable (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [Entry()], policy: .never))
    }
}

/// On the Home Screen: a note, a voice note or a picture with one tap.
struct CaptureWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "capture", provider: Now()) { _ in
            HStack(spacing: 10) {
                button(.note, "Note", "square.and.pencil")
                button(.voice, "Voice", "mic")
                button(.picture, "Picture", "photo")
            }
            .containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Put On Stack")
        .supportedFamilies([.systemMedium])
    }

    private func button(_ launch: Launch, _ title: LocalizedStringKey, _ symbol: String) -> some View {
        Link(destination: launch.url) {
            VStack(spacing: 8) {
                Image(systemName: symbol).font(.title2)
                Text(title).font(.caption)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.tint.opacity(0.12), in: .rect(cornerRadius: 16))
        }
    }
}

/// On the Lock Screen and as a small widget, which have one link each.
struct NoteWidget: Widget {
    var body: some WidgetConfiguration { single(.note, "New Note", "square.and.pencil") }
}

struct VoiceWidget: Widget {
    var body: some WidgetConfiguration { single(.voice, "Record Voice", "mic") }
}

@MainActor private func single(_ launch: Launch, _ title: LocalizedStringKey, _ symbol: String) -> some WidgetConfiguration {
    StaticConfiguration(kind: launch.rawValue, provider: Now()) { _ in
        ZStack {
            AccessoryWidgetBackground()
            Image(systemName: symbol).font(.title2)
        }
        .widgetURL(launch.url)
        .containerBackground(.background, for: .widget)
    }
    .configurationDisplayName(title)
    .supportedFamilies([.systemSmall, .accessoryCircular])
}

// In Control Center, on the Lock Screen and on the Action button.

struct NoteControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "note-control") {
            ControlWidgetButton(action: NewNoteIntent()) { Label("New Note", systemImage: "square.and.pencil") }
        }
        .displayName("New Note")
    }
}

struct VoiceControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "voice-control") {
            ControlWidgetButton(action: RecordVoiceIntent()) { Label("Record Voice", systemImage: "mic") }
        }
        .displayName("Record Voice")
    }
}

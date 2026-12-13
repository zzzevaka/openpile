import SwiftUI
import WidgetKit

@main
struct Widgets: WidgetBundle {
    var body: some Widget { NoteWidget() }
}

struct Now: TimelineProvider {
    struct Entry: TimelineEntry { let date = Date.now }
    func placeholder(in _: Context) -> Entry { Entry() }
    func getSnapshot(in _: Context, completion: @escaping @Sendable (Entry) -> Void) { completion(Entry()) }
    func getTimeline(in _: Context, completion: @escaping @Sendable (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [Entry()], policy: .never))
    }
}

/// On the Home Screen and the Lock Screen: opens the window for a new note.
struct NoteWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "note", provider: Now()) { _ in
            ZStack {
                AccessoryWidgetBackground()
                Image(systemName: "square.and.pencil").font(.title2)
            }
            .widgetURL(Launcher.newNoteURL)
            .containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("New Note")
        .supportedFamilies([.systemSmall, .accessoryCircular])
    }
}

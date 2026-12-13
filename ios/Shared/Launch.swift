import Foundation
import Observation

/// The window for a new note, asked for from outside the app.
@MainActor @Observable
final class Launcher {
    static let shared = Launcher()
    var newNote = false

    /// For the widgets, which are links.
    nonisolated static let newNoteURL = URL(string: "putonstack://note")!
}

import SwiftUI

/// What the hotkeys and the menu do, and the windows for it.
@MainActor @Observable
final class AppController {
    static let shared = AppController()

    let hotkeys = Hotkeys()
    let draft = Draft()
    /// The open note in the window of the stack.
    var selected: String?
    /// Which notes that window lists.
    var place = Place.stack
    private(set) var capturing = false

    @ObservationIgnored private var stack: Stack { .shared }
    /// From the menu bar, which is there as long as the app.
    @ObservationIgnored var openWindow: OpenWindowAction?
    @ObservationIgnored private lazy var composer = FloatingPanel(ComposeView().environment(self)) { [unowned self] in draft.clear() }
    @ObservationIgnored private lazy var pill = FloatingPanel(PillView().environment(self), glass: false) { [unowned self] in draft.discardRecording() }
    @ObservationIgnored private var version: Int?

    func start() {
        hotkeys.actions = [.stack: showStack, .note: newNote, .record: record, .screenshot: screenshot]
        hotkeys.listen()
        stack.activate()
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { Stack.shared.activate() }
        }
        Task {
            // Notes change by themselves: an agent has tagged one, or a reminder is over. And only
            // the next reminders are handed over to the system.
            for tick in 1... {
                try? await Task.sleep(for: .seconds(2))
                let now = try? stack.core.ask("version", as: Int.self)
                if tick % 300 == 0 { stack.activate() } else if now != version { stack.reload() }
                version = now
            }
        }
    }

    func showStack() {
        openWindow?(id: "stack")
        NSApp.activate()
    }

    func show(note: String) {
        place = stack.item(note)?.place ?? .stack
        stack.queries = [:]
        selected = note
        showStack()
    }

    /// The window for a note, with what is in it already if it is open.
    func newNote() { composer.show() }

    /// Starts a recording, or ends it and opens the window with what was said.
    func record() {
        if draft.recorder.isRecording { return finishRecording() }
        if draft.transcribing { return newNote() }
        draft.record { [unowned self] in finishing() }
        // In the window if it is open, which has a place for it.
        if !composer.isVisible { pill.show(key: false) }
    }

    func finishRecording() {
        finishing()
        Task { await draft.finishRecording() }
    }

    private func finishing() {
        pill.orderOut(nil)
        newNote()
    }

    func discardRecording() {
        pill.orderOut(nil)
        draft.discardRecording()
    }

    /// The microphone is not there or not allowed: the window says so.
    func recordingFailed() { finishing() }

    /// Lets the user choose a part of the screen and opens the window with it.
    func screenshot() {
        guard !capturing else { return }
        capturing = true
        Task {
            defer { capturing = false }
            let open = composer.isVisible
            composer.orderOut(nil) // it may cover what is wanted
            let picture = await Screenshot.take()
            if let picture { draft.add([picture]) }
            if picture != nil || open { newNote() }
        }
    }

    func save() {
        Task {
            await draft.save(to: stack)
            composer.orderOut(nil)
        }
    }

    func cancel() {
        draft.clear()
        composer.orderOut(nil)
    }

    /// A recording that is still running is kept, with the rest of the draft.
    func quit() {
        draft.keepRecording()
        if !draft.isEmpty { stack.addNote(draft.words, files: draft.files) }
    }
}

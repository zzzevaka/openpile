import SwiftUI

/// What the hotkeys and the menu do, and the windows for it.
@MainActor @Observable
final class AppController {
    static let shared = AppController()

    let hotkeys = Hotkeys()
    let draft = Draft()
    /// The open note in the window of the stack.
    var selected: String?
    /// The same when the window is narrow and shows either the list or a note.
    var path: [String] = []
    /// Which notes that window lists.
    var place = Place.stack
    var windowIsOpen = false
    /// The one of the stack.
    @ObservationIgnored weak var window: NSWindow?
    /// What was in front when the stack was shown.
    @ObservationIgnored private var before: NSRunningApplication?
    private(set) var capturing = false

    @ObservationIgnored private var stack: Stack { .shared }
    /// From the menu bar, which is there as long as the app.
    @ObservationIgnored var openWindow: OpenWindowAction?
    @ObservationIgnored private lazy var composer = FloatingPanel(ComposeView().environment(self).environment(Stack.shared).environment(Lock.shared)) { [unowned self] in draft.clear() }
    @ObservationIgnored private var version: Int?

    func start() {
        hotkeys.actions = [.stack: toggleStack, .note: toggleNote, .record: record, .screenshot: screenshot]
        hotkeys.listen()
        ShellCommand.install()
        stack.startSync()
        stack.activate()
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { Stack.shared.activate() }
        }
        Task {
            // Notes change by themselves: an agent has tagged one, or a reminder is over. And only
            // the next reminders are handed over to the system.
            for tick in 1... {
                try? await Task.sleep(for: .seconds(2))
                let now = try? stack.storage.dataVersion()
                if tick % 300 == 0 { stack.activate() } else if now != version { stack.reload() }
                version = now
            }
        }
    }

    /// The hotkey also puts the window away again, if it is the one that the user is in.
    private func toggleStack() {
        guard NSApp.isActive, let window, window.isOnActiveSpace, let key = NSApp.keyWindow, key === window || key.sheetParent === window else {
            return showStack()
        }
        window.close()
        // An app without an icon in the Dock stays in front without a window.
        guard let before, !before.isTerminated else { return }
        NSApp.yieldActivation(to: before)
        before.activate()
    }

    /// What is written stays until the window is shown again. A recording is not hidden.
    private func toggleNote() {
        if composer.isVisible, composer.isKeyWindow, !draft.recorder.isRecording { composer.orderOut(nil) } else { newNote() }
    }

    func showStack() {
        if let front = NSWorkspace.shared.frontmostApplication, front != .current { before = front }
        openWindow?(id: "stack")
        NSApp.activate()
        // A window that is opened for the first time is there only a moment later.
        Task { @MainActor in
            await Task.yield()
            await window?.comeForward()
        }
    }

    func show(note: String) {
        place = stack.item(note)?.place ?? .stack
        stack.queries = [:]
        selected = note
        path = [note]
        showStack()
    }

    /// The window for a note, with what is in it already if it is open.
    func newNote() {
        // In the folder that is open. The archive takes nothing new.
        if !composer.isVisible, draft.isEmpty { draft.place = windowIsOpen && place != .archive ? place : .stack }
        composer.show()
    }

    /// The same window, with a recording that is running; or ends the recording.
    func record() {
        newNote()
        if draft.recorder.isRecording { Task { await draft.finishRecording() } } else { draft.record() }
    }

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
            if await draft.save(to: stack) { composer.orderOut(nil) }
        }
    }

    func cancel() {
        draft.clear()
        composer.orderOut(nil)
    }

    /// A recording that is still running is kept, with the rest of the draft.
    func quit() {
        draft.keepRecording()
        if !draft.isEmpty { stack.addNote(draft.words, files: draft.files, in: draft.place) }
    }
}

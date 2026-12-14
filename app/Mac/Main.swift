import SwiftUI
import UserNotifications

@main
enum Main {
    static func main() {
        // The command line for agents and scripts. The system's own arguments begin with a dash.
        if let command = CommandLine.arguments.dropFirst().first, !command.hasPrefix("-") || command == "--help" {
            exit(CommandLineTool.run(Array(CommandLine.arguments.dropFirst())))
        }
        MacApp.main()
    }
}

struct MacApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    private let app = AppController.shared

    var body: some Scene {
        Window("OpenPile", id: "stack") {
            if !AppDelegate.isTesting { LockedWindow().environment(Stack.shared).environment(app).environment(Lock.shared) }
        }
        .defaultSize(width: 980, height: 680)
        .defaultLaunchBehavior(AppDelegate.isTesting ? .suppressed : .presented)
        .commands {
            CommandGroup(replacing: .newItem) { Button("New note") { app.newNote() }.keyboardShortcut("n") }
            CommandGroup(replacing: .appInfo) { Button("About OpenPile") { About.show() } }
        }
        MenuBarExtra {
            MenuBar().environment(app)
        } label: {
            MenuBarIcon().environment(app)
        }
        Settings { SettingsView().environment(app).environment(Lock.shared) }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// The tests run inside the app and must not touch the user's notes or hotkeys.
    static let isTesting = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil

    private let taps = NotificationTaps { AppController.shared.show(note: $0) }

    func applicationWillFinishLaunching(_: Notification) {
        guard !Self.isTesting else { return }
        UNUserNotificationCenter.current().delegate = taps
    }

    func applicationDidFinishLaunching(_: Notification) {
        guard !Self.isTesting else { return }
        AppController.shared.start()
    }

    /// Opened again while it runs, as from Finder.
    func applicationShouldHandleReopen(_: NSApplication, hasVisibleWindows _: Bool) -> Bool {
        AppController.shared.showStack()
        return false
    }

    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { false }

    func applicationWillTerminate(_: Notification) {
        if !Self.isTesting { AppController.shared.quit() }
    }
}

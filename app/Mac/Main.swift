import SwiftUI
import UserNotifications

@main
enum Main {
    static func main() {
        // Agents start the app like this, see docs/DEVELOPMENT.md.
        if CommandLine.arguments.dropFirst().first == "mcp" {
            exit(pos_mcp(Stack.database.path(percentEncoded: false)))
        }
        MacApp.main()
    }
}

struct MacApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    private let app = AppController.shared

    var body: some Scene {
        Window("Put On Stack", id: "stack") {
            if !AppDelegate.isTesting { StackWindow().environment(Stack.shared).environment(app) }
        }
        .defaultSize(width: 980, height: 680)
        .defaultLaunchBehavior(AppDelegate.isTesting ? .suppressed : .presented)
        .commands { CommandGroup(replacing: .newItem) { Button("New note") { app.newNote() }.keyboardShortcut("n") } }
        MenuBarExtra {
            MenuBar().environment(app)
        } label: {
            MenuBarIcon().environment(app)
        }
        Settings { SettingsView().environment(app) }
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

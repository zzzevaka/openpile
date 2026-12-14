import SwiftUI
import UserNotifications

@main
struct OpenPileApp: App {
    @Environment(\.scenePhase) private var phase
    private let taps = NotificationTaps { Stack.shared.path = [.note($0)] }

    init() {
        UNUserNotificationCenter.current().delegate = taps
        // Not only with the window: iCloud also starts the app in the background.
        Stack.shared.startSync()
    }

    var body: some Scene {
        WindowGroup {
            StackView()
                .environment(Stack.shared)
                .environment(Lock.shared)
                // Downloaded while the app was open.
                .onChange(of: AppleModel.isReady) { if AppleModel.isReady { Stack.shared.activate() } }
                .onOpenURL { if $0 == Launcher.newNoteURL { Launcher.shared.newNote = true } }
        }
        .onChange(of: phase, initial: true) {
            guard phase == .active else { return }
            Stack.shared.activate()
        }
    }
}

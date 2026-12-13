import SwiftUI
import UserNotifications

@main
struct PutOnStackApp: App {
    @Environment(\.scenePhase) private var phase
    private let taps = NotificationTaps()

    init() { UNUserNotificationCenter.current().delegate = taps }

    var body: some Scene {
        WindowGroup {
            StackView()
                .environment(Stack.shared)
                // Downloaded while the app was open.
                .onChange(of: AppleModel.isReady) { if AppleModel.isReady { Stack.shared.activate() } }
                .onOpenURL { if $0 == Launcher.newNoteURL { Launcher.shared.newNote = true } }
        }
        .onChange(of: phase, initial: true) {
            guard phase == .active else { return }
            // Downloaded by earlier versions, gigabytes in all.
            try? FileManager.default.removeItem(at: .applicationSupportDirectory.appending(path: "models"))
            Stack.shared.activate()
        }
    }
}

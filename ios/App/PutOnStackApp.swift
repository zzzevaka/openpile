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
                .environment(SpeechModel.shared)
                // Downloaded while the app was open.
                .onChange(of: AppleModel.isReady) { if AppleModel.isReady { Stack.shared.activate() } }
                .onOpenURL { Launcher.shared.pending = Launch(url: $0) }
        }
        .onChange(of: phase, initial: true) {
            guard phase == .active else { return }
            SpeechModel.shared.resume()
            Stack.shared.activate()
        }
    }
}

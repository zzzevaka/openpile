import UserNotifications

/// Keeps the system's pending notifications equal to the reminders in storage.
enum Notifications {
    static func update(_ core: Core) {
        guard let planned = try? core.ask("notifications", as: [String: Planned].self) else { return }
        let center = UNUserNotificationCenter.current()
        center.removeAllPendingNotificationRequests()
        for (id, p) in planned {
            let content = UNMutableNotificationContent()
            content.title = p.title
            content.body = p.body
            content.sound = .default
            let wait = max(1, Date(ms: p.at).timeIntervalSinceNow)
            center.add(UNNotificationRequest(identifier: id, content: content, trigger: UNTimeIntervalNotificationTrigger(timeInterval: wait, repeats: false)))
        }
    }

    /// Asks for permission when a reminder is set, so the question has an obvious reason.
    static func allow(_ core: Core) async {
        _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
        update(core)
    }
}

/// Shows reminders also while the app is open, and opens the note on a tap.
final class NotificationTaps: NSObject, UNUserNotificationCenterDelegate {
    private let open: @MainActor (_ note: String) -> Void
    init(open: @escaping @MainActor (_ note: String) -> Void) { self.open = open }

    func userNotificationCenter(_: UNUserNotificationCenter, willPresent _: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .sound, .list]
    }

    func userNotificationCenter(_: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        // "<note>:<time>"
        let item = response.notification.request.identifier.split(separator: ":").first.map(String.init)
        if let item { await open(item) }
    }
}

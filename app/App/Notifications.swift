import UserNotifications

/// Keeps the system's pending notifications equal to the reminders in storage.
enum Notifications {
    static func update(_ storage: Storage) async {
        guard let planned = try? Planned.all(for: storage.itemsToRemind()) else { return }
        let center = UNUserNotificationCenter.current()
        center.removeAllPendingNotificationRequests()
        for (id, p) in planned {
            let content = UNMutableNotificationContent()
            content.title = p.title
            content.body = p.body
            content.sound = .default
            let wait = max(1, p.at.timeIntervalSinceNow)
            // Handed over at once, in order: two updates must not interleave.
            center.add(UNNotificationRequest(identifier: id, content: content, trigger: UNTimeIntervalNotificationTrigger(timeInterval: wait, repeats: false)), withCompletionHandler: nil)
        }
        // Answered after the requests above: woken in the background, the app is not suspended before they are done.
        _ = await center.pendingNotificationRequests()
    }

    /// Asks for permission when a reminder is set, so the question has an obvious reason.
    static func allow(_ storage: Storage) async {
        _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
        await update(storage)
    }
}

/// Shows reminders also while the app is open, and opens the note on a tap. While the app runs (on the Mac
/// always), a notification of a note that no longer reminds is not shown.
final class NotificationTaps: NSObject, UNUserNotificationCenterDelegate {
    private let open: @MainActor (_ note: String) -> Void
    private let reminds: @MainActor (_ note: String) -> Bool
    init(open: @escaping @MainActor (_ note: String) -> Void, reminds: @escaping @MainActor (_ note: String) -> Bool = { Stack.shared.reminds($0) }) {
        (self.open, self.reminds) = (open, reminds)
    }

    func userNotificationCenter(_: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        if let item = Self.note(of: notification), !(await reminds(item)) { return [] }
        return [.banner, .sound, .list]
    }

    func userNotificationCenter(_: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        if let item = Self.note(of: response.notification) { await open(item) }
    }

    /// "<note>:<time>"
    private static func note(of notification: UNNotification) -> String? {
        notification.request.identifier.split(separator: ":").first.map(String.init)
    }
}

import AppKit

/// A part of the screen, chosen by the user with the system's own tool.
@MainActor
enum Screenshot {
    /// Nil if the user has changed their mind.
    static func take() async -> Stack.NewFile? {
        // Without the permission there would be only the wallpaper.
        guard CGPreflightScreenCaptureAccess() else {
            CGRequestScreenCaptureAccess()
            askForAccess()
            return nil
        }
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
        let tool = Process()
        tool.executableURL = URL(filePath: "/usr/sbin/screencapture")
        tool.arguments = ["-i", "-x", "-o", "-t", "png", file.path(percentEncoded: false)]
        await withCheckedContinuation { done in
            tool.terminationHandler = { _ in done.resume() }
            do { try tool.run() } catch { done.resume() }
        }
        return Pictures.proportions(of: file) == nil ? nil : .init(kind: .image, url: file)
    }

    private static func askForAccess() {
        NSApp.activate()
        let alert = NSAlert()
        alert.messageText = String(localized: "Screenshots need your permission")
        alert.informativeText = String(localized: "Turn on Put On Stack in System Settings → Privacy & Security → Screen & System Audio Recording, then restart the app.")
        alert.addButton(withTitle: String(localized: "Open Settings"))
        alert.addButton(withTitle: String(localized: "Restart"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        switch alert.runModal() {
        case .alertFirstButtonReturn:
            NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")!)
        case .alertSecondButtonReturn: restart()
        default: break
        }
    }

    static func restart() {
        let next = NSWorkspace.OpenConfiguration()
        next.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: next) { _, _ in
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }
}

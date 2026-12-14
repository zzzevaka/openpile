import LocalAuthentication
import SwiftUI

/// Shows the notes only after Face ID, Touch ID or the password of the device. Off unless the user wants it, on each
/// device by itself. It hides the notes, it does not encrypt them: new ones can be added without it.
@MainActor @Observable
final class Lock {
    static let shared = Lock()

    private(set) var isOn: Bool
    private(set) var isLocked: Bool
    /// The question comes by itself once, then only from the button: an answer may bring the app to the front again.
    @ObservationIgnored private var asked = false
    @ObservationIgnored private var asking = false
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let authenticate: (_ reason: String) async -> Answer

    enum Answer { case yes, no
        /// The device has no password, so there is nothing to ask for.
        case impossible
    }

    private static let key = "lock"

    init(defaults: UserDefaults = .standard, authenticate: @escaping (String) async -> Answer = Lock.ask) {
        (self.defaults, self.authenticate) = (defaults, authenticate)
        let on = defaults.bool(forKey: Self.key)
        (isOn, isLocked) = (on, on)
    }

    /// Both take the user's finger, face or password.
    func set(_ on: Bool) async {
        guard on != isOn, !asking else { return }
        let answer = await question(on ? String(localized: "lock your notes") : String(localized: "stop locking your notes"))
        guard answer == .yes || answer == .impossible && !on else { return }
        (isOn, isLocked) = (on, false)
        defaults.set(on, forKey: Self.key)
    }

    func lock() {
        guard isOn, !isLocked else { return }
        (isLocked, asked) = (true, false)
    }

    /// `byItself`: the user has not pressed anything.
    func unlock(byItself: Bool = false) async {
        guard isLocked, !asking, !(byItself && asked) else { return }
        asked = true
        // A password that is gone must not keep the user from the notes for ever.
        if await question(String(localized: "show your notes")) != .no { isLocked = false }
    }

    /// The user wants something else. The next time it asks by itself again.
    func stopAsking() {
        guard isLocked, asking else { return }
        asked = false
        Self.context?.invalidate()
    }

    private func question(_ reason: String) async -> Answer {
        asking = true
        defer { asking = false }
        return await authenticate(reason)
    }

    private static var context: LAContext?

    private static func ask(_ reason: String) async -> Answer {
        let context = LAContext()
        Self.context = context
        defer { Self.context = nil }
        var error: NSError?
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &error) else {
            return (error as? LAError)?.code == .passcodeNotSet ? .impossible : .no
        }
        #if os(macOS)
        let window = NSApp.keyWindow
        #endif
        guard (try? await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)) == true else { return .no }
        #if os(macOS)
        Task { await comeBack(to: window) }
        #endif
        return .yes
    }

    #if os(macOS)
    /// The question is a window of the system. When it closes, the system puts the app in front that was there before
    /// this one, a moment later: this one has no icon in the Dock and does not count.
    private static func comeBack(to window: NSWindow?) async {
        for wait in [0, 150, 350, 500] {
            try? await Task.sleep(for: .milliseconds(wait))
            if NSApp.isActive, window?.isKeyWindow != false { continue }
            NSApp.activate()
            window?.orderFrontRegardless()
            window?.makeKey()
        }
    }
    #endif

    /// What the device asks for first.
    static let name: LocalizedStringKey = {
        let context = LAContext()
        _ = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        return switch context.biometryType {
        case .faceID: "Require Face ID"
        case .touchID: "Require Touch ID"
        default: "Require password"
        }
    }()
}

struct LockToggle: View {
    @Environment(Lock.self) private var lock

    var body: some View {
        Toggle(Lock.name, systemImage: "lock", isOn: Binding { lock.isOn } set: { on in Task { await lock.set(on) } })
    }
}

/// In place of the notes.
struct LockView: View {
    @Environment(Lock.self) private var lock

    var body: some View {
        ContentUnavailableView {
            Label("Locked", systemImage: "lock")
        } actions: {
            Button("Unlock") { Task { await lock.unlock() } }.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

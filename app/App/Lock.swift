import LocalAuthentication
import SwiftUI

/// Locked folders open only after Face ID, Touch ID or the password of the device. Once it has been given, they stay open
/// until the iPhone app goes to the background, or the Mac's window is closed or the Mac is locked or sleeps. It hides
/// the notes, it does not encrypt them; the command line never shows them.
@MainActor @Observable
final class Lock {
    static let shared = Lock()

    private(set) var isLocked = true
    /// The question comes by itself once, then only from the button: an answer may bring the app to the front again.
    @ObservationIgnored private var asked = false
    @ObservationIgnored private var asking = false
    @ObservationIgnored private let authenticate: (_ reason: String) async -> Answer

    enum Answer { case yes, no
        /// The device has no password, so there is nothing to ask for.
        case impossible
    }

    init(authenticate: @escaping (String) async -> Answer = Lock.ask) {
        self.authenticate = authenticate
    }

    /// Locking a folder or ending that takes the user's finger, face or password, too. Without a password there is
    /// nothing to lock with.
    func allow(locking: Bool) async -> Bool {
        guard !asking else { return false }
        let answer = await question(locking ? String(localized: "lock the folder") : String(localized: "stop locking the folder"))
        if answer == .yes { isLocked = false }
        return answer == .yes || answer == .impossible && !locking
    }

    /// A locked folder that has not been opened yet: it and its notes are not shown.
    func keepsClosed(_ place: Place, of stack: Stack) -> Bool { isLocked && stack.isLocked(place) }

    func lock() {
        guard !isLocked else { return }
        (isLocked, asked) = (true, false)
    }

    /// `byItself`: the user has not pressed anything.
    func unlock(byItself: Bool = false) async {
        guard isLocked, !asking, !(byItself && asked) else { return }
        asked = true
        // A password that is gone must not keep the user from the notes for ever.
        if await question(String(localized: "open the locked folders")) != .no { isLocked = false }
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

/// In place of the notes. It asks by itself only while the app is in front: locking happens when the app goes to the
/// background or the Mac is locked, and a question then would fail and not come again by itself.
struct LockView: View {
    @Environment(Lock.self) private var lock
    #if os(macOS)
    @Environment(\.controlActiveState) private var state
    private var inFront: Bool { state == .key }
    #else
    @Environment(\.scenePhase) private var phase
    private var inFront: Bool { phase == .active }
    #endif

    var body: some View {
        ContentUnavailableView {
            Label("Locked", systemImage: "lock")
        } actions: {
            Button("Unlock") { Task { await lock.unlock() } }.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onChange(of: inFront, initial: true) { if inFront { Task { await lock.unlock(byItself: true) } } }
    }
}

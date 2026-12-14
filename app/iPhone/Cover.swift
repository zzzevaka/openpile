import SwiftUI

/// Hides the app while it is not in front, if the notes are locked: the system takes a picture of it for the app
/// switcher. A window of its own, to be above everything that is open.
@MainActor
final class Cover {
    private var window: UIWindow?

    func show() {
        guard window == nil, let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }).first else { return }
        let cover = UIWindow(windowScene: scene)
        cover.windowLevel = .alert + 1
        cover.rootViewController = UIHostingController(rootView: Image(systemName: "lock").font(.largeTitle).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(.background))
        cover.isHidden = false
        window = cover
    }

    func hide() { window = nil }
}

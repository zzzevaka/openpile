import SwiftUI

/// Hides the app while it is not in front, if the notes are locked: the system takes a picture of it for the app
/// switcher. A window of its own, to be above everything that is open.
@MainActor
final class Cover {
    /// That of the window that it hides.
    weak var scene: UIWindowScene?
    private var window: UIWindow?

    func show() {
        guard window == nil, let scene else { return }
        let cover = UIWindow(windowScene: scene)
        cover.windowLevel = .alert + 1
        cover.rootViewController = UIHostingController(rootView: Image(systemName: "lock").font(.largeTitle).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(.background))
        cover.isHidden = false
        window = cover
    }

    func hide() { window = nil }
}

/// Finds the scene of the window that a view is in.
struct SceneReader: UIViewRepresentable {
    let found: (UIWindowScene) -> Void

    final class Marker: UIView {
        var found: (UIWindowScene) -> Void = { _ in }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if let scene = window?.windowScene { found(scene) }
        }
    }

    func makeUIView(context _: Context) -> Marker {
        let marker = Marker()
        marker.isUserInteractionEnabled = false
        marker.found = found
        return marker
    }

    func updateUIView(_: Marker, context _: Context) {}
}

import SwiftUI

/// A small window above all others, on the screen with the mouse. It takes the keyboard
/// without bringing the app to the front, so that the user is back where they were afterwards.
final class FloatingPanel: NSPanel {
    private let cancel: () -> Void

    /// `cancel`: the user has closed it with Esc.
    init(_ content: some View, glass: Bool = true, cancel: @escaping () -> Void) {
        self.cancel = cancel
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel, .fullSizeContentView], backing: .buffered, defer: true)
        // The window follows the size of its content.
        let sized = content.onGeometryChange(for: CGSize.self) { $0.size } action: { [unowned self] in fit($0) }
        let host = NSHostingView(rootView: sized.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top).ignoresSafeArea())
        host.sizingOptions = []
        contentView = host
        setContentSize(host.fittingSize)
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        isFloatingPanel = true
        hidesOnDeactivate = false
        isMovableByWindowBackground = true
        isOpaque = false
        backgroundColor = .clear
        hasShadow = glass
        animationBehavior = .utilityWindow
    }

    override var canBecomeKey: Bool { true }

    override func cancelOperation(_: Any?) {
        orderOut(nil)
        cancel()
    }

    /// `key`: it takes the keyboard.
    func show(key: Bool = true) {
        if !isVisible {
            let mouse = NSEvent.mouseLocation
            let screen = (NSScreen.screens.first { $0.frame.contains(mouse) } ?? .main)?.visibleFrame ?? .zero
            setFrameTopLeftPoint(NSPoint(x: screen.midX - frame.width / 2, y: screen.maxY - screen.height / 4))
        }
        if key { makeKeyAndOrderFront(nil) } else { orderFrontRegardless() }
    }

    /// The top stays where it is while the content grows.
    private func fit(_ size: CGSize) {
        guard size.height > 0, size != frame.size else { return }
        setFrame(NSRect(x: frame.minX, y: frame.maxY - size.height, width: size.width, height: size.height), display: true)
    }
}

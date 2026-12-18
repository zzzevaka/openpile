import ObjectiveC
import SwiftUI

/// The system's window for choosing photos, `PHPickerViewController`. Not linked: PhotosUI brings some thousand
/// libraries with it, which would be loaded whenever the app starts. So it is asked for by name, when it is needed.
enum PhotoPicker {
    /// `PHPickerConfigurationAssetRepresentationModeCurrent`.
    private static let current = 1
    private static let framework = Bundle(path: "/System/Library/Frameworks/PhotosUI.framework")

    /// Takes a second, so before the user asks for it.
    static func prepare() { Task.detached(priority: .utility) { _ = framework?.load() } }

    /// Nil if the system has changed.
    @MainActor static func controller(done: @escaping @MainActor ([NSItemProvider]) -> Void) -> UIViewController? {
        _ = framework?.load()
        guard let configurations = NSClassFromString("PHPickerConfiguration") as? NSObject.Type,
              let filters = NSClassFromString("PHPickerFilter") as? NSObject.Type,
              let images = filters.perform(NSSelectorFromString("imagesFilter"))?.takeUnretainedValue(),
              let pickers = NSClassFromString("PHPickerViewController") as? UIViewController.Type else { return nil }
        let configuration = configurations.init()
        configuration.setValue(0, forKey: "selectionLimit") // as many as wanted
        configuration.setValue(images, forKey: "filter")
        // As they are, without making JPEGs of them first, which took seconds.
        configuration.setValue(PhotoPicker.current, forKey: "preferredAssetRepresentationMode")
        let allocated = (pickers as AnyObject).perform(NSSelectorFromString("alloc"))?.takeUnretainedValue()
        guard let picker = allocated?.perform(NSSelectorFromString("initWithConfiguration:"), with: configuration)?.takeRetainedValue() as? UIViewController else { return nil }
        let delegate = Delegate(done: done)
        picker.setValue(delegate, forKey: "delegate")
        objc_setAssociatedObject(picker, &Delegate.key, delegate, .OBJC_ASSOCIATION_RETAIN)
        return picker
    }

    private final class Delegate: NSObject {
        nonisolated(unsafe) static var key = 0
        private let done: @MainActor ([NSItemProvider]) -> Void
        init(done: @escaping @MainActor ([NSItemProvider]) -> Void) { self.done = done }

        /// Of `PHPickerViewControllerDelegate`.
        @MainActor @objc(picker:didFinishPicking:) func picker(_: UIViewController, didFinishPicking results: [NSObject]) {
            done(results.compactMap { $0.value(forKey: "itemProvider") as? NSItemProvider })
        }
    }
}

struct PhotoPickerView: UIViewControllerRepresentable {
    let done: @MainActor ([NSItemProvider]) -> Void

    func makeUIViewController(context _: Context) -> UIViewController { PhotoPicker.controller(done: done) ?? UIViewController() }
    func updateUIViewController(_: UIViewController, context _: Context) {}
}

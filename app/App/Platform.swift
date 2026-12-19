import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#else
import UIKit
#endif

#if os(macOS)
extension NSWindow {
    /// In front and the one that takes the keys. The system may refuse a menu bar app at first, or put another app in front a
    /// moment later, as after the question for Touch ID or when the Mac has just woken up: it is asked again for a while.
    func comeForward() async {
        for wait in [0, 100, 250, 500] {
            try? await Task.sleep(for: .milliseconds(wait))
            if NSApp.isActive, isVisible, isKeyWindow { continue }
            if !isOnSomeScreen { center() } // its screen is gone, as after the Mac slept with another display
            NSApp.activate()
            orderFrontRegardless()
            makeKey()
        }
    }

    private var isOnSomeScreen: Bool { NSScreen.screens.contains { $0.visibleFrame.intersects(frame) } }
}
#endif

enum Pasteboard {
    static func copy(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #else
        UIPasteboard.general.string = text
        #endif
    }
}

enum Pictures {
    /// What has been shown, so that it is there at once when a note is opened again. A file never changes, its name is new.
    nonisolated(unsafe) private static let shown: NSCache<NSString, CGImage> = {
        let cache = NSCache<NSString, CGImage>()
        cache.totalCostLimit = 200 << 20 // bytes
        return cache
    }()

    private static func key(_ file: URL, _ pixels: Int) -> NSString { "\(pixels) \(file.path)" as NSString }

    /// Shown before, so it need not wait.
    static func loaded(_ file: URL?, pixels: Int) -> CGImage? { file.flatMap { shown.object(forKey: key($0, pixels)) } }

    /// Decoded off the main thread, and no larger than needed.
    static func load(_ file: URL, pixels: Int) async -> CGImage? {
        if let image = loaded(file, pixels: pixels) { return image }
        let image = await Task.detached(priority: .userInitiated) { () -> CGImage? in
            guard let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return nil }
            return CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: pixels,
            ] as CFDictionary)
        }.value
        if let image { shown.setObject(image, forKey: key(file, pixels), cost: image.bytesPerRow * image.height) }
        return image
    }

    /// Width to height, from the header of the file.
    static func proportions(of file: URL) -> CGFloat? {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let p = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = p[kCGImagePropertyPixelWidth] as? CGFloat, let height = p[kCGImagePropertyPixelHeight] as? CGFloat, width > 0, height > 0
        else { return nil }
        let turned = (p[kCGImagePropertyOrientation] as? UInt32 ?? 1) > 4
        return turned ? height / width : width / height
    }

    /// As a temporary file, named by what is in it: other apps that get the picture go by the name.
    static func file(of data: Data) -> Stack.NewFile? {
        let type = CGImageSourceCreateWithData(data as CFData, nil).flatMap(CGImageSourceGetType).flatMap { UTType($0 as String) }
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).\(type?.preferredFilenameExtension ?? "png")")
        guard (try? data.write(to: file)) != nil, proportions(of: file) != nil else { return nil }
        return .init(kind: .image, url: file)
    }
}

/// Chooses pictures: on the iPhone from the photo library, on the Mac from the files.
struct PicturePicker<Label: View>: View {
    let add: ([Stack.NewFile]) -> Void
    @ViewBuilder let label: Label
    #if os(macOS)
    @State private var choosing = false

    var body: some View {
        Button { choosing = true } label: { label }
            .fileImporter(isPresented: $choosing, allowedContentTypes: [.image], allowsMultipleSelection: true) { result in
                add(((try? result.get()) ?? []).compactMap { (try? Data(contentsOf: $0)).flatMap(Pictures.file) })
            }
    }
    #else
    @State private var choosing = false

    var body: some View {
        Button { choosing = true } label: { label }
            .onAppear { PhotoPicker.prepare() }
            .sheet(isPresented: $choosing) {
                PhotoPickerView { photos in
                    choosing = false
                    guard !photos.isEmpty else { return }
                    Task {
                        // All at once: a photo may have to come from iCloud first.
                        let files = await withTaskGroup(of: (Int, Stack.NewFile?).self) { group in
                            for (i, photo) in photos.enumerated() {
                                group.addTask { (i, await photo.image().flatMap(Pictures.file)) }
                            }
                            var files: [(Int, Stack.NewFile?)] = []
                            for await file in group { files.append(file) }
                            return files.sorted { $0.0 < $1.0 }.compactMap(\.1)
                        }
                        add(files)
                    }
                }
                .ignoresSafeArea()
            }
    }
    #endif
}

/// The user leaves the app, and it may be ended without another word.
var leaving: NotificationCenter.Publisher {
    #if os(macOS)
    NotificationCenter.default.publisher(for: NSApplication.willTerminateNotification)
    #else
    NotificationCenter.default.publisher(for: UIApplication.willResignActiveNotification)
    #endif
}

#if os(iOS)
private extension NSItemProvider {
    func image() async -> Data? {
        guard let type = registeredContentTypes.first(where: { $0.conforms(to: .image) }) else { return nil }
        return await withCheckedContinuation { done in
            _ = loadDataRepresentation(for: type) { data, _ in done.resume(returning: data) }
        }
    }
}
#endif

#if os(iOS)
extension Color {
    /// Behind the lists and notes: in the dark the gray of a new note's window rather than black.
    static let page = Color(UIColor { $0.userInterfaceStyle == .dark ? .secondarySystemBackground : .systemBackground })
}
#endif

extension View {
    /// The background of a whole screen.
    func pageBackground() -> some View {
        #if os(macOS)
        self
        #else
        background(Color.page)
        #endif
    }

    func inlineTitle() -> some View {
        #if os(macOS)
        self
        #else
        navigationBarTitleDisplayMode(.inline)
        #endif
    }

    func lowercaseInput() -> some View {
        #if os(macOS)
        self
        #else
        textInputAutocapitalization(.never)
        #endif
    }
}

/// Where the user allows the microphone.
@MainActor func openMicrophoneSettings() {
    #if os(macOS)
    NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!)
    #else
    UIApplication.shared.open(URL(string: UIApplication.openSettingsURLString)!)
    #endif
}

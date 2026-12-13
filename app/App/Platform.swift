import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#else
import PhotosUI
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
    /// Decoded off the main thread, and no larger than needed.
    static func load(_ file: URL, pixels: Int) async -> CGImage? {
        await Task.detached {
            guard let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return nil }
            return CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: pixels,
            ] as CFDictionary)
        }.value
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

    /// As a temporary file. Its type is read from the content, whatever the name says.
    static func file(of data: Data) -> Stack.NewFile? {
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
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
    @State private var picked: [PhotosPickerItem] = []

    var body: some View {
        PhotosPicker(selection: $picked, matching: .images) { label }
            .onChange(of: picked) {
                guard !picked.isEmpty else { return }
                let new = picked
                picked = []
                Task {
                    var files: [Stack.NewFile] = []
                    for item in new {
                        if let data = try? await item.loadTransferable(type: Data.self), let file = Pictures.file(of: data) { files.append(file) }
                    }
                    add(files)
                }
            }
    }
    #endif
}

extension View {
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

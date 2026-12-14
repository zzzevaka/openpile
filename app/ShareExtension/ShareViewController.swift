import SwiftUI
import UniformTypeIdentifiers

/// "OpenPile" in the share sheet: shows what is shared and takes a comment.
@objc(ShareViewController)
final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
        let view = ShareView(items: items) { [weak self] in
            self?.extensionContext?.completeRequest(returningItems: nil)
        }
        let host = UIHostingController(rootView: view)
        addChild(host)
        host.view.frame = self.view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        self.view.addSubview(host.view)
        host.didMove(toParent: self)
    }
}

struct ShareView: View {
    let items: [NSExtensionItem]
    let close: () -> Void
    @State private var text = ""
    @State private var comment = ""
    @State private var pictures: [Picture] = []
    @State private var loaded = false
    @State private var error: String?

    struct Picture: Identifiable {
        let id = UUID()
        var data: Data
        var fileExtension: String
        /// What is shown. Ten photos in full size are more than the memory that an extension gets.
        let small: UIImage?

        init(data: Data, fileExtension: String) {
            (self.data, self.fileExtension) = (data, fileExtension)
            small = CGImageSourceCreateWithData(data as CFData, nil).flatMap {
                CGImageSourceCreateThumbnailAtIndex($0, 0, [
                    kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: 1200,
                ] as CFDictionary)
            }.map { UIImage(cgImage: $0) }
        }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("Comment", text: $comment, axis: .vertical).font(.title3)
                    if !text.isEmpty { Text(text).foregroundStyle(.secondary) }
                    ForEach(pictures) { picture in
                        if let image = picture.small {
                            Image(uiImage: image).resizable().scaledToFit().clipShape(.rect(cornerRadius: 12))
                        }
                    }
                    if let error { Text(error).foregroundStyle(.red) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding()
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark", action: close) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark", action: save).disabled(!loaded || (text.isEmpty && pictures.isEmpty))
                }
            }
        }
        .task { await load() }
    }

    private func load() async {
        var lines: [String] = []
        for item in items {
            let providers = item.attachments ?? []
            if let words = item.attributedContentText?.string, !words.isEmpty { lines.append(words) }
            for provider in providers {
                if let type = provider.registeredTypeIdentifiers.compactMap(UTType.init).first(where: { $0.conforms(to: .image) }),
                   let data = await provider.data(of: type) {
                    pictures.append(Picture(data: data, fileExtension: type.preferredFilenameExtension ?? "png"))
                } else if provider.canLoadObject(ofClass: URL.self), let url = await provider.object(URL.self), !url.isFileURL {
                    lines.append(url.absoluteString)
                } else if provider.canLoadObject(ofClass: String.self), let words = await provider.object(String.self) {
                    lines.append(words)
                }
            }
        }
        // Apps often give the same text twice.
        text = lines.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.joined(separator: "\n")
        loaded = true
    }

    private func save() {
        let comment = comment.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            let about = [comment, text].filter { !$0.isEmpty }.joined(separator: "\n\n")
            try Inbox.put(text: about.isEmpty ? nil : about, pictures: pictures.map { ($0.data, $0.fileExtension) })
            close()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private extension NSItemProvider {
    func data(of type: UTType) async -> Data? {
        await withCheckedContinuation { done in
            _ = loadDataRepresentation(for: type) { data, _ in done.resume(returning: data) }
        }
    }

    func object<T: _ObjectiveCBridgeable & Sendable>(_ type: T.Type) async -> T? where T._ObjectiveCType: NSItemProviderReading {
        await withCheckedContinuation { done in
            _ = loadObject(ofClass: type) { value, _ in done.resume(returning: value) }
        }
    }
}

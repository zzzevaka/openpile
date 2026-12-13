import AppIntents
import Photos
import SwiftUI

/// For the Action button: the window for a new note, with its buttons for dictation and a
/// picture. The system has no such window of its own, so this opens the app.
struct NewNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "New Note"
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Launcher.shared.pending = .note
        return .result()
    }
}

/// The same without opening the app, as far as the system's own windows go. The text is
/// typed or dictated with the microphone of the keyboard; then a picture can be added.
struct SaveNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "Save Note"

    @Parameter(title: "Text", requestValueDialog: "What to remember?") var text: String

    static var parameterSummary: some ParameterSummary { Summary("Save \(\.$text)") }

    @MainActor func perform() async throws -> some IntentResult & ShowsSnippetIntent {
        let id = try Stack.shared.add(.text, text: text)
        return .result(snippetIntent: SavedNoteIntent(note: id))
    }
}

/// What was saved and the latest pictures. Shown again after every tap in it.
struct SavedNoteIntent: SnippetIntent {
    static let title: LocalizedStringResource = "Saved Note"
    static let isDiscoverable = false

    @Parameter(title: "Note") var note: String

    init() {}
    init(note: String) { self.note = note }

    @MainActor func perform() async throws -> some IntentResult & ShowsSnippetView {
        let item = try Stack.shared.core.ask("get", ["id": note], as: Item.self)
        let hasPicture = item?.attachmentPath != nil
        return .result(view: SavedNoteView(
            note: note,
            text: item?.contentText ?? "",
            attached: hasPicture ? item.flatMap { Stack.shared.url(of: $0) }.flatMap { UIImage(contentsOfFile: $0.path(percentEncoded: false)) } : nil,
            latest: hasPicture ? [] : LatestPictures.load(),
            canAsk: !hasPicture && LatestPictures.mustAsk
        ))
    }
}

struct AddPictureIntent: AppIntent {
    static let title: LocalizedStringResource = "Add Picture to Note"
    static let isDiscoverable = false

    @Parameter(title: "Note") var note: String
    @Parameter(title: "Picture") var picture: String

    init() {}
    init(note: String, picture: String) { (self.note, self.picture) = (note, picture) }

    @MainActor func perform() async throws -> some IntentResult {
        try Stack.shared.attach(Stack.file(of: await LatestPictures.data(of: picture)), to: note)
        return .result()
    }
}

/// Opens the app, since only there it can ask for the access to the pictures.
struct AllowPicturesIntent: AppIntent {
    static let title: LocalizedStringResource = "Allow Pictures"
    static let isDiscoverable = false
    static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        return .result()
    }
}

private struct SavedNoteView: View {
    let note: String
    let text: String
    let attached: UIImage?
    let latest: [LatestPictures.Picture]
    let canAsk: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(text, systemImage: "checkmark.circle.fill").lineLimit(3)
            if let attached { thumbnail(attached) }
            if !latest.isEmpty {
                HStack(spacing: 8) {
                    ForEach(latest) { picture in
                        Button(intent: AddPictureIntent(note: note, picture: picture.id)) { thumbnail(picture.image) }.buttonStyle(.plain)
                    }
                }
            }
            if canAsk {
                Button(intent: AllowPicturesIntent()) { Label("Show latest pictures here", systemImage: "photo").frame(maxWidth: .infinity) }
                    .buttonStyle(.bordered)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding()
    }

    private func thumbnail(_ image: UIImage) -> some View {
        Image(uiImage: image).resizable().scaledToFill().frame(width: 72, height: 96).clipShape(.rect(cornerRadius: 10))
    }
}

/// The newest pictures of the library, screenshots included.
enum LatestPictures {
    struct Picture: Identifiable {
        var id: String
        var image: UIImage
    }

    static var mustAsk: Bool { PHPhotoLibrary.authorizationStatus(for: .readWrite) == .notDetermined }

    static func load(count: Int = 4) -> [Picture] {
        guard [.authorized, .limited].contains(PHPhotoLibrary.authorizationStatus(for: .readWrite)) else { return [] }
        let newest = PHFetchOptions()
        newest.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        newest.fetchLimit = count
        let options = PHImageRequestOptions()
        options.isSynchronous = true
        options.resizeMode = .fast
        var pictures: [Picture] = []
        PHAsset.fetchAssets(with: .image, options: newest).enumerateObjects { asset, _, _ in
            PHImageManager.default().requestImage(for: asset, targetSize: CGSize(width: 288, height: 288), contentMode: .aspectFill, options: options) { image, _ in
                if let image { pictures.append(Picture(id: asset.localIdentifier, image: image)) }
            }
        }
        return pictures
    }

    static func data(of id: String) async throws -> Data {
        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [id], options: nil).firstObject else { throw CocoaError(.fileNoSuchFile) }
        let options = PHImageRequestOptions()
        options.isNetworkAccessAllowed = true // the original may be in iCloud only
        return try await withCheckedThrowingContinuation { done in
            PHImageManager.default().requestImageDataAndOrientation(for: asset, options: options) { data, _, _, info in
                if let data { done.resume(returning: data) } else { done.resume(throwing: info?[PHImageErrorKey] as? any Error ?? CocoaError(.fileReadUnknown)) }
            }
        }
    }
}

struct Shortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: NewNoteIntent(), phrases: ["New note in \(.applicationName)"], shortTitle: "New Note", systemImageName: "square.and.pencil")
        AppShortcut(intent: SaveNoteIntent(), phrases: ["Save a note to \(.applicationName)"], shortTitle: "Save Note", systemImageName: "text.badge.plus")
    }
}

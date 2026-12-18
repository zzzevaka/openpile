import Foundation
import SwiftUI
import Testing
@testable import OpenPile

@MainActor
struct AppTests {
    func folder() throws -> URL {
        let url = URL.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    @Test func sharedCapturesArriveOnceAndInOrder() throws {
        let inbox = try folder()
        try Inbox.put(text: "first", folder: inbox)
        Thread.sleep(forTimeInterval: 0.01)
        try Inbox.put(text: nil, pictures: [(Data([1, 2]), "png"), (Data([3]), "jpg")], folder: inbox)
        // What cannot be stored stays for the next time.
        Inbox.takeAll(folder: inbox) { _, _ in throw CocoaError(.fileWriteOutOfSpace) }
        var taken: [(String?, [Int])] = []
        Inbox.takeAll(folder: inbox) { capture, files in
            taken.append((capture.text, try files.map { try Data(contentsOf: $0).count }))
        }
        #expect(taken.map(\.0) == ["first", nil])
        #expect(taken.map(\.1) == [[], [2, 1]])
        Inbox.takeAll(folder: inbox) { _, _ in Issue.record("taken twice") }
    }

    @Test func notesAreEditedTaggedAndDeleted() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        try stack.storage.create("buy milk")
        stack.reload()
        let item = try #require(stack.items(in: .stack).first)
        stack.set(.title, of: item, to: "Milk")
        stack.addTag("Shop", to: item)
        try stack.remind(item, at: .now.addingTimeInterval(3600), repeating: Repeat(every: 2, unit: .day))
        let changed = try #require(stack.items(in: .stack).first)
        #expect(changed.title == "Milk" && changed.tags.map(\.name) == ["Shop"])
        #expect(changed.reminder?.label.hasSuffix("every 2 days") == true)
        #expect(throws: CoreError.self) { try stack.remind(item, at: .now.addingTimeInterval(-3600), repeating: nil) }
        stack.queries[.stack] = "nothing like this"
        #expect(stack.items(in: .stack).isEmpty)
        stack.queries[.stack] = "mil"
        #expect(stack.items(in: .stack).count == 1)
        stack.delete(item)
        // The editing of a field ends only when the note is gone.
        stack.set(.text, of: item, to: "typed last")
        #expect(stack.items(in: .stack).isEmpty && stack.error == nil)
    }

    @Test func picturesAreNamedByWhatIsInThem() throws {
        let png = try picture()
        let image = try #require(CGImageSourceCreateWithURL(png.url as CFURL, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) })
        let jpeg = NSMutableData()
        let to = try #require(CGImageDestinationCreateWithData(jpeg, "public.jpeg" as CFString, 1, nil))
        CGImageDestinationAddImage(to, image, nil)
        #expect(CGImageDestinationFinalize(to) && png.url.pathExtension == "png")
        #expect(Pictures.file(of: jpeg as Data)?.url.pathExtension == "jpeg")
    }

    @Test func aPictureShownOnceIsThereAtOnce() async throws {
        let file = try picture().url
        #expect(Pictures.loaded(file, pixels: 100) == nil)
        let image = try #require(await Pictures.load(file, pixels: 100))
        #expect(Pictures.loaded(file, pixels: 100) === image && Pictures.loaded(file, pixels: 50) == nil)
    }

    /// A small picture that can be read.
    func picture() throws -> Stack.NewFile {
        let context = try #require(CGContext(data: nil, width: 8, height: 4, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                             bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        let image = try #require(context.makeImage())
        return try #require(Pictures.file(of: Self.png(image)))
    }

    static func png(_ image: CGImage) -> Data {
        let data = NSMutableData()
        let to = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(to, image, nil)
        CGImageDestinationFinalize(to)
        return data as Data
    }

    func recording() throws -> URL {
        let file = try folder().appending(path: "a.wav")
        try Data([1]).write(to: file)
        return file
    }

    @Test func attachmentsComeAndGoWithTheirFiles() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, transcribe: { _ in "" }, readPicture: { _ in "" }, remindersChanged: { _, _ in }))
        stack.addNote("buy milk", files: [.init(kind: .audio, url: try recording(), text: "buy milk"), try picture()])
        stack.addPictures([try picture(), try picture()], to: try #require(stack.items(in: .stack).first))
        var item = try #require(stack.items(in: .stack).first)
        #expect(item.attachments.map(\.kind) == [.audio, .image, .image, .image])
        #expect(item.text == "buy milk" && stack.error == nil)
        func count() throws -> Int { try FileManager.default.contentsOfDirectory(atPath: stack.files.path(percentEncoded: false)).count }
        #expect(try count() == 4)
        stack.remove(item.attachments[1])
        item = try #require(stack.items(in: .stack).first)
        #expect(item.attachments.count == 3)
        #expect(try count() == 3)
        stack.delete(item)
        #expect(try count() == 0)
        #expect(Pictures.file(of: Data([1, 2, 3])) == nil, "not a picture")
    }

    @Test func aDraftKeepsWhatWasSaidAndItsRecording() async throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        let draft = Draft()
        #expect(draft.isEmpty)
        draft.text = "call Tom"
        draft.add([.init(kind: .audio, url: try recording(), text: "call Tom"), try picture()])
        draft.remove(try #require(draft.pictures.first))
        #expect(draft.files.count == 1 && !draft.isEmpty)
        #expect(await draft.save(to: stack))
        #expect(draft.isEmpty)
        let item = try #require(stack.items(in: .stack).first)
        #expect(item.text == "call Tom" && item.attachments.map(\.kind) == [.audio])

        let file = try picture()
        draft.add([file])
        draft.clear()
        #expect(!FileManager.default.fileExists(atPath: file.url.path(percentEncoded: false)))
        #expect(await draft.save(to: stack))
        #expect(stack.items(in: .stack).count == 1, "nothing to save")

        // It cannot be saved: nothing is thrown away.
        let lost = try picture()
        try FileManager.default.removeItem(at: lost.url)
        (draft.text, draft.place) = ("important", .stack)
        draft.add([lost])
        #expect(await draft.save(to: stack) == false)
        #expect(draft.text == "important" && draft.error != nil)
    }

    @Test func everyPictureHasAPlaceInTheAlbum() {
        #expect(Album<EmptyView>.rows(5) == [0..<2, 2..<5])
        for n in 1...20 {
            let rows = Album<EmptyView>.rows(n)
            #expect(rows.flatMap(Array.init) == Array(0..<n) && rows.allSatisfy { 1...3 ~= $0.count }, "\(n)")
        }
    }

    @Test func aNoteGoesToOtherPlacesAndBack() throws {
        let stack = Stack(data: try folder(), services: Services(modelReady: { false }, remindersChanged: { _, _ in }))
        stack.addNote("buy milk")
        // Into a new folder, as from the menu of the note.
        stack.setFolder(.init(item: stack.items(in: .stack).first), name: "Home")
        let home = try #require(stack.folders.first)
        #expect(stack.items(in: home.place).count == 1 && stack.places == [.stack, home.place, .archive])
        stack.queries[home.place] = "bread"
        #expect(stack.items(in: home.place).isEmpty)
        stack.queries[home.place] = nil
        stack.move(try #require(stack.items(in: home.place).first), to: .archive)
        #expect(stack.items(in: .archive).count == 1)
        stack.addNote("in the folder", in: home.place)
        #expect(stack.items(in: .stack).isEmpty && stack.items(in: home.place).count == 1)
        stack.setFolder(.init(folder: home), name: "House")
        #expect(stack.name(of: home.place) == "House")
        stack.path = [.place(home.place)]
        stack.delete(home)
        #expect(stack.items(in: .stack).count == 1 && stack.path.isEmpty && stack.error == nil)
    }

    @Test func shortNotesHaveALanguage() {
        #expect(NoteLanguage.name(of: "buy milk") == "English")
        #expect(NoteLanguage.name(of: "Comprar pan y leche") == "Spanish")
        for known in ["buy milk", "Email Tom", "ok", "4471", "Llamar a Carlos", "Call Мария about the contract", "买牛奶"] {
            #expect(NoteLanguage.isKnown(known), "\(known)")
        }
        for unknown in ["купить молоко", "проверить логи в Grafana", "Zadzwonić do mamy jutro rano"] {
            #expect(!NoteLanguage.isKnown(unknown), "\(unknown)")
        }
    }

    /// Text recognition fails in GitHub's virtual Macs.
    nonisolated static var isVirtualMac: Bool {
        var virtual: Int32 = 0
        var size = MemoryLayout<Int32>.size
        return sysctlbyname("kern.hv_vmm_present", &virtual, &size, nil, 0) == 0 && virtual == 1
    }

    @Test(.disabled(if: isVirtualMac)) func textInAPictureIsRead() async throws {
        let text = Text(verbatim: "Booking reference\nQX7L2M").font(.system(size: 48)).foregroundStyle(.black).padding().background(.white)
        let png = Self.png(try #require(ImageRenderer(content: text).cgImage))
        let file = try folder().appending(path: "a.png")
        try png.write(to: file)
        #expect(try await ScreenText.read(file).contains("Booking reference"))
    }
}

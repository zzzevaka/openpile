import Foundation
import Testing
@testable import OpenPile

/// Several devices and a server between them that behaves as iCloud does.
struct ReplicaTests {
    final class Server {
        var records: [String: (content: Storage.Content, version: Int)] = [:]
        /// Names in the order they changed; a record that is not there has been deleted.
        var log: [String] = []

        /// Sends what has changed, then takes over what the others have changed.
        func sync(_ s: Storage) throws {
            for _ in 0..<5 {
                try send(s)
                try fetch(s)
                if try s.unsent().isEmpty { return }
            }
            Issue.record("does not come to an end")
        }

        func send(_ s: Storage) throws {
            for (name, exists) in try s.unsent() {
                guard exists, let out = try s.outgoing(name) else {
                    if records.removeValue(forKey: name) != nil { log.append(name) }
                    try s.sentDeletion(of: name)
                    continue
                }
                if let there = records[name], out.system != "\(there.version)" {
                    try s.receive(name, there.content, system: "\(there.version)")
                } else if records[name] == nil, out.system != nil {
                    _ = try s.receiveDeletion(of: name)
                } else {
                    records[name] = (out.content, log.count)
                    try s.sent(name, out.content, system: "\(log.count)")
                    log.append(name)
                }
            }
        }

        func fetch(_ s: Storage, reversed: Bool = false) throws {
            let seen = try s.state("seen").flatMap(Int.init) ?? 0
            let names = Set(log[seen...]).sorted()
            for name in reversed ? names.reversed() : names {
                if let there = records[name] {
                    try s.receive(name, there.content, system: "\(there.version)", file: try s.needsFile(name) ? "\(name).png" : nil)
                } else {
                    _ = try s.receiveDeletion(of: name)
                }
            }
            try s.setState("seen", "\(log.count)")
        }
    }

    let a: Storage, b: Storage, server = Server()

    init() throws {
        func storage() throws -> Storage { try Storage(URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite")) }
        (a, b) = (try storage(), try storage())
    }

    func sync() throws { for s in [a, b, a, b] { try server.sync(s) } }

    /// Everything that is shown, to compare the devices.
    func all(_ s: Storage) throws -> [String] {
        let folders = try s.folders()
        return try folders.map { "\($0)" } + ([.stack, .archive] + folders.map(\.place)).flatMap { place in
            try s.items(in: place).map { i in
                "\(place) \(i.id) \(i.createdAt) \(i.title) | \(i.text) | \(i.tags.map(\.name).sorted()) \(i.suggestedTags) \(String(describing: i.reminder)) \(i.attachments.map { "\($0.kind) \($0.id) \($0.text ?? "-")" }.sorted()) \(i.comments)"
            }
        }.sorted()
    }

    func same() throws {
        #expect(try all(a) == all(b))
        #expect(try a.unsent().isEmpty && b.unsent().isEmpty)
    }

    @Test func notesArriveWithAllThatTheyHave() throws {
        let home = try a.setFolder(name: "Home")
        let id = try a.create("купить молоко", files: [.init(kind: .image, path: "1.png"), .init(kind: .audio, path: "2.wav", text: "молоко")], in: home.place)
        try a.complete(try #require(try a.claim()), Card(title: "Молоко", description: "Купить", tags: ["еда"]))
        try a.addTag("shop", to: id)
        try a.remind(id, at: "2099-01-01T09:00", repeating: Repeat(every: 2, unit: .week))
        try b.create("already there")
        try sync()
        try same()
        let item = try b.item(id)
        #expect(item.title == "Молоко" && item.place == home.place && item.attachments.filter { $0.path != nil }.count == 2)
        #expect(try b.items(in: home.place, query: "молоко").count == 1 && b.itemsToRemind().count == 1)
        #expect(try item.jobStatus == .completed && b.claim()?.item != id, "its card is made once")
        #expect(try a.items(in: .stack).map(\.title) == ["already there"])
    }

    @Test func attachmentsCanArriveBeforeTheirNote() throws {
        let home = try a.setFolder(name: "Home")
        let id = try a.create("x", files: [.init(kind: .image, path: "1.png")], in: home.place)
        try server.send(a)
        try server.fetch(b, reversed: false) // attachment, folder, note
        #expect(try b.item(id).attachments.count == 1)
        try same()
        let gone = try a.create("y", files: [.init(kind: .image, path: "2.png")])
        try server.send(a)
        _ = try a.delete(gone)
        try sync()
        try same()
        #expect(try b.items(in: .stack).isEmpty)
    }

    @Test func aNoteWhoseFolderIsNotThereYetIsSeen() throws {
        let home = try a.setFolder(name: "Home")
        try a.create("x", in: home.place)
        try server.send(a)
        try server.fetch(b, reversed: true)
        try same()
        server.records["folder-\(home.id)"] = nil
        let c = try Storage(URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite"))
        try server.fetch(c)
        #expect(try c.items(in: .stack).count == 1)
    }

    @Test func changesOfDifferentPartsAreBothKept() throws {
        let id = try a.create("call Tom")
        try a.addTag("one", to: id)
        try sync()
        let home = try b.setFolder(name: "Home")
        try a.set(.title, of: id, to: "Tom")
        try a.addTag("two", to: id)
        try b.move(id, to: home.place)
        try b.remind(id, at: "2099-01-01T09:00")
        try b.addTag("three", to: id)
        try b.removeTag(try #require(try b.item(id).tags.first { $0.name == "one" }).id, from: id)
        try sync()
        try same()
        let item = try a.item(id)
        #expect(item.title == "Tom" && item.place == home.place && item.reminder != nil && Set(item.tags.map(\.name)) == ["two", "three"])
    }

    @Test func commentsOfBothDevicesAreKeptAndDeletionsStay() throws {
        let id = try a.create("fix the build")
        let first = try a.addComment("on it", author: "agent", to: id)
        try sync()
        try same()
        #expect(try b.item(id).comments.map(\.author) == ["agent"])
        // At the same time: an answer on one device, a new comment and a deletion on the other.
        try b.addComment("thanks", to: id)
        try a.addComment("done", author: "agent", to: id)
        try a.deleteComment(first)
        try sync()
        try same()
        #expect(try a.item(id).comments.map(\.text).sorted() == ["done", "thanks"])
        #expect(try b.item(id).comments.first { $0.text == "thanks" }?.author == nil)
    }

    @Test func aLockedFolderIsLockedEverywhere() throws {
        let secret = try a.setFolder(name: "Secret")
        try sync()
        try a.lockFolder(secret.id, true)
        try b.setFolder(secret.id, name: "Private")
        try sync()
        try same()
        #expect(try b.folders() == [Folder(id: secret.id, name: "Private", locked: true)])
        // Made on both before they met: one folder, locked if either was.
        let twinA = try a.setFolder(name: "Work"), twinB = try b.setFolder(name: "work")
        try b.lockFolder(twinB.id, true)
        _ = twinA
        try sync()
        try same()
        #expect(try a.folders().filter { TagName.key($0.name) == "work" }.map(\.locked) == [true])
    }

    @Test func notesDraggedOnBothDevicesAreInTheSameOrder() throws {
        func titles(_ s: Storage) throws -> String { try s.items(in: .stack).map(\.title).joined() }
        let n = try "abcde".map { letter in
            Thread.sleep(forTimeInterval: 0.002)
            return try a.create("\(letter)")
        }
        try sync()
        #expect(try titles(b) == "edcba")
        // Different notes, and the title of one that is dragged on the other device.
        try a.move(n[0], below: nil)
        try b.move(n[4], below: n[1])
        try b.set(.title, of: n[0], to: "A")
        try sync()
        #expect(try titles(a) == "Adcbe" && titles(b) == "Adcbe")
        // Two into the same gap: exactly the same position.
        try a.move(n[1], below: n[0])
        try b.move(n[4], below: n[0])
        try sync()
        #expect(try titles(a) == "Aebdc" && titles(b) == "Aebdc")
        // The same note: the later one.
        try a.move(n[2], below: nil)
        Thread.sleep(forTimeInterval: 0.01)
        try b.move(n[2], below: n[1])
        try sync()
        #expect(try titles(a) == "Aebcd" && titles(b) == "Aebcd")
        try b.create("f")
        try sync()
        #expect(try titles(a) == "fAebcd")
        try same()
    }

    @Test func theLaterChangeOfTheSameTextWins() throws {
        let id = try a.create("first")
        try sync()
        try a.set(.text, of: id, to: "from a")
        Thread.sleep(forTimeInterval: 0.01)
        try b.set(.text, of: id, to: "from b")
        // Whoever comes first.
        for s in [b, a, b] { try server.sync(s) }
        try same()
        #expect(try a.item(id).text == "from b")
    }

    @Test func whatIsDeletedStaysDeleted() throws {
        let id = try a.create("x", files: [.init(kind: .image, path: "1.png")]), other = try a.create("y")
        try sync()
        _ = try a.delete(id)
        try b.set(.title, of: id, to: "changed there")
        try sync()
        try same()
        #expect(try a.items(in: .stack).map(\.id) == [other])
        #expect(server.records.count == 1)
        // Never sent at all.
        _ = try a.delete(try a.create("z"))
        try sync()
        try same()
    }

    @Test(arguments: [true, false]) func foldersOfTheSameNameBecomeOne(firstIsKept: Bool) throws {
        let ids = firstIsKept ? ["1", "2"] : ["2", "1"]
        let first = try a.setFolder(ids[0], name: "Работа"), second = try b.setFolder(ids[1], name: "работа")
        try a.create("x", in: first.place)
        try b.create("y", in: second.place)
        try sync()
        try same()
        // Each side has moved its notes itself, not one of them the notes of the other.
        let folder = try #require(try a.folders().first)
        #expect(try folder.id == "1" && a.folders().count == 1 && a.items(in: folder.place).count == 2)
        try a.setFolder(folder.id, name: "Work")
        try sync()
        #expect(try b.folders().map(\.name) == ["Work"])
        try b.deleteFolder(folder.id)
        try sync()
        try same()
        #expect(try a.items(in: .stack).count == 2 && a.folders().isEmpty)
    }

    @Test func aChangeWhileItIsSentIsSentNext() throws {
        let id = try a.create("x"), name = "note-\(id)"
        let out = try #require(try a.outgoing(name))
        try a.set(.title, of: id, to: "Later")
        try a.sent(name, out.content, system: "0")
        #expect(try a.unsent().map(\.name) == [name])
        server.records[name] = (out.content, 0)
        server.log = [name]
        try sync()
        #expect(try b.item(id).title == "Later")
    }

    /// Another account, or the server has lost everything: nothing is lost and nothing is there twice.
    @Test func everythingCanBeSentAgain() throws {
        let home = try a.setFolder(name: "Home")
        try a.create("x", files: [.init(kind: .image, path: "1.png")], in: home.place)
        try sync()
        let before = try all(a)
        try a.sendEverything()
        try sync()
        try same()
        #expect(try all(a) == before)
        let again = Server()
        for s in [a, b] {
            try s.sendEverything()
            try s.setState("seen", nil)
        }
        for s in [a, b, a] { try again.sync(s) }
        try same()
        #expect(try all(a) == before && again.records.count == 3)
    }

    /// Signed in again: what was done without the server still counts.
    @Test func whatWasDoneBeforeEverythingIsSentAgainCounts() throws {
        let gone = try a.create("gone"), edited = try a.create("x")
        try sync()
        _ = try a.delete(gone)
        try b.set(.title, of: edited, to: "older")
        Thread.sleep(forTimeInterval: 0.01)
        try a.set(.title, of: edited, to: "newer")
        try a.sendEverything()
        try server.sync(b)
        try sync()
        try same()
        #expect(try b.items(in: .stack).map(\.title) == ["newer"])
    }

    /// The app from the App Store has another server than the one from Xcode.
    @Test func anotherServerGetsEverythingAndDeletesNothing() throws {
        for s in [a, b] { try s.use(server: "one") }
        try a.create("x", files: [.init(kind: .image, path: "1.png")], in: try a.setFolder(name: "Home").place)
        try sync()
        let before = try all(a)
        try a.use(server: "one")
        #expect(try a.unsent().isEmpty && a.state("seen") != nil)
        let other = Server()
        for s in [a, b, a] {
            try s.use(server: "two")
            try other.sync(s)
        }
        try same()
        #expect(try all(a) == before && other.records.count == 3)
    }

    @Test func whatANewerVersionAddsIsKept() throws {
        let id = try a.create("x"), name = "note-\(id)"
        try sync()
        server.records[name]!.content["color"] = "red"
        server.records[name]!.version = 99
        server.log.append(name)
        try server.fetch(b)
        try b.set(.title, of: id, to: "Title")
        try server.send(b)
        #expect(server.records[name]?.content["color"] == "red" && server.records[name]?.content["title"] == "Title")
    }
}

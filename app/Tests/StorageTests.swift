import Foundation
import Testing
@testable import OpenPile

struct StorageTests {
    let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite")
    let s: Storage

    init() throws { s = try Storage(file) }

    func card(_ title: String, _ description: String = "desc") -> Card { Card(title: title, description: description, tags: ["Дизайн", "rust"]) }
    func claim() throws -> Job { try #require(try s.claim()) }
    func find(_ query: String, in place: Place = .stack) throws -> Int { try s.items(in: place, query: query).count }

    @Test func anEditByTheUserWins() throws {
        let id = try s.create("купить молоко и хлеб")
        #expect(try s.item(id).titleSource == .ownWords && s.item(id).jobStatus == .pending)
        // Typed while the model is busy.
        try s.set(.title, of: id, to: "Моё")
        let job = try claim()
        #expect(job.item == id)
        try s.complete(job, card("Покупки"))
        let item = try s.item(id)
        #expect(item.title == "Моё" && item.titleSource == .user && item.suggestedTags.count == 2)
    }

    @Test func tagsAreTheSameHoweverWritten() throws {
        let a = try s.create("a"), b = try s.create("b")
        try s.complete(try claim(), card("t"))
        try s.addTag("дизайн", to: a)
        try s.addTag(" #ДИЗАЙН ", to: a)
        #expect(try s.item(a).tags.map(\.name) == ["дизайн"] && s.item(a).suggestedTags == ["rust"])
        try s.addTag("Дизайн", to: b)
        try s.addTag("two", to: a)
        #expect(try s.item(a).tags.map(\.name) == ["дизайн", "two"], "in the order they were added")
        #expect(try s.tags().map(\.notes) == [2, 1])
        _ = try s.delete(b)
        try s.removeTag(try #require(try s.item(a).tags.first).id, from: a)
        #expect(try s.tags().map(\.name) == ["two"], "an unused tag is gone")
        #expect(throws: CoreError.badTag) { try s.addTag(" # ", to: a) }
        #expect(throws: CoreError.badTag) { try s.addTag(String(repeating: "x", count: 41), to: a) }
        #expect(TagName.key("и\u{306}") == TagName.key("й"))
        #expect(TagName.clean("  ##  Мой   тег ") == "Мой тег")
    }

    @Test func commentsAreAddedInOrderAndDeleted() throws {
        let s = try Storage(URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite"))
        let id = try s.create("task")
        let question = try s.addComment(" which branch? ", author: "Claude", to: id, at: Date(timeIntervalSince1970: 1))
        try s.addComment("main", author: " ", to: id, at: Date(timeIntervalSince1970: 2))
        let comments = try s.item(id).comments
        #expect(comments.map(\.text) == ["which branch?", "main"] && comments.map(\.author) == ["Claude", nil])
        #expect(throws: CoreError.emptyComment) { try s.addComment("  ", to: id) }
        #expect(throws: CoreError.notFound) { try s.addComment("x", to: "none") }
        try s.deleteComment(question)
        #expect(try s.item(id).comments.map(\.text) == ["main"])
        _ = try s.delete(id)
        #expect(try s.db.rows("SELECT 1 FROM comments") { _ in }.isEmpty)
    }

    @Test func notesOfLockedOrUnknownFoldersCanBeHidden() throws {
        let s = try Storage(URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite"))
        let secret = try s.setFolder(name: "Secret"), home = try s.setFolder(name: "Home")
        let hidden = try s.create("salary", in: secret.place), shown = try s.create("milk", in: home.place), stacked = try s.create("call")
        try s.lockFolder(secret.id, true)
        // A note whose folder has not come from another device yet: on the stack, but it may be a locked one.
        let stranger = try s.create("letter")
        _ = try s.db.run("UPDATE items SET place='unknown' WHERE id=?1", stranger)
        #expect(try s.folders(hidingLocked: true).map(\.name) == ["Home"] && s.folders().count == 2)
        #expect(try Set(s.items(in: .stack).map(\.id)) == [stacked, stranger])
        #expect(try s.items(in: .stack, hidingLocked: true).map(\.id) == [stacked])
        #expect(try s.items(in: secret.place, hidingLocked: true).isEmpty && s.items(in: home.place, hidingLocked: true).map(\.id) == [shown])
        #expect(throws: CoreError.notFound) { try s.item(hidden, hidingLocked: true) }
        #expect(throws: CoreError.notFound) { try s.item(stranger, hidingLocked: true) }
        #expect(try s.item(shown, hidingLocked: true).id == shown && s.item(hidden).id == hidden)
    }

    @Test func typedTagsAreCompleted() {
        let names = ["work", "Bug", "ai-auto", "Работа", "home work", "bugfix"]
        #expect(TagName.completions(of: "b", among: names, besides: []) == ["Bug", "bugfix"])
        #expect(TagName.completions(of: "#BU", among: names, besides: ["bug"]) == ["bugfix"])
        #expect(TagName.completions(of: "bug", among: names, besides: []) == ["bugfix"], "not the one typed")
        #expect(TagName.completions(of: "wo", among: names, besides: []) == ["work", "home work"])
        #expect(TagName.completions(of: "auto", among: names, besides: []) == ["ai-auto"])
        #expect(TagName.completions(of: "раб", among: names, besides: []) == ["Работа"])
        #expect(TagName.completions(of: "or", among: names, besides: []).isEmpty, "only the starts of words")
        #expect(TagName.completions(of: " ", among: names, besides: []).isEmpty)
    }

    @Test func notesAreWhereTheyHaveBeenDragged() throws {
        func titles(_ place: Place = .stack) throws -> String { try s.items(in: place).map(\.title).joined() }
        let a = try s.create("a"), b = try s.create("b"), c = try s.create("c")
        #expect(try titles() == "cba")
        try s.move(a, below: c)
        #expect(try titles() == "cab")
        try s.move(c, below: b)
        #expect(try titles() == "abc")
        try s.move(b, below: nil)
        #expect(try titles() == "bac")
        try s.move(b, below: nil)
        #expect(try titles() == "bac")
        let d = try s.create("d")
        #expect(try titles() == "dbac", "a new note is on top")
        // Always into the same gap, until there is no room in it.
        for i in 0..<100 { try s.move(i.isMultiple(of: 2) ? a : c, below: b) }
        #expect(try titles() == "dbca")
        try s.create("e")
        #expect(try titles() == "edbca")
        try s.move(d, to: .archive)
        try s.move(d, below: nil)
        #expect(throws: CoreError.notFound) { try s.move(a, below: d) }
        #expect(throws: CoreError.notFound) { try s.move("gone", below: nil) }
        #expect(try titles() == "ebca" && titles(.archive) == "d")
    }

    /// As it was before notes could be dragged.
    @Test func theNotesOfAnOlderVersionAreKept() throws {
        let a = try s.create("a"), b = try s.create("b")
        try s.db.script("""
            DROP TRIGGER sync_items_update; ALTER TABLE items DROP COLUMN position; PRAGMA user_version=1; DELETE FROM sync_pending;
            CREATE TRIGGER sync_items_update AFTER UPDATE OF place ON items BEGIN SELECT 1; END;
            """)
        let new = try Storage(file)
        #expect(try new.items(in: .stack).map(\.id) == [b, a])
        try new.move(a, below: nil)
        #expect(try new.items(in: .stack).map(\.id) == [a, b])
        #expect(try new.unsent().map(\.name) == ["note-\(a)"])
    }

    @Test func searchFindsWordsPartsAndSigns() throws {
        let bank = try s.create("Позвонить в банк насчёт карты")
        try s.create("скидка 50% на всё")
        try s.create("цена 500")
        #expect(try s.items(in: .stack, query: "БАНК").map(\.id) == [bank])
        #expect(try find("ба") == 1 && find("БА") == 1 && find("0%") == 1, "too short for the index")
        #expect(try find("\"50%") == 0 && find("  ") == 3)
        try s.set(.title, of: bank, to: "Квартальный отчёт")
        try s.set(.text, of: bank, to: "про бюджет")
        try s.addTag("финансы", to: bank)
        #expect(try find("квартал") == 1 && find("бюджет") == 1 && find("финанс") == 1 && find("карты") == 0)
        #expect(try s.items(in: .stack, tag: "#Финансы").map(\.id) == [bank])
    }

    @Test func whatIsGoneIsGone() throws {
        let id = try s.create("x")
        let job = try claim()
        _ = try s.delete(id)
        #expect(try s.claim() == nil && s.items(in: .stack).isEmpty)
        #expect(throws: CoreError.notFound) { try s.complete(job, card("late")) }
        #expect(throws: CoreError.notFound) { try s.item(id) }
        #expect(throws: CoreError.notFound) { try s.delete(id) }
        #expect(throws: CoreError.notFound) { try s.set(.title, of: id, to: "t") }
        #expect(throws: CoreError.notFound) { try s.addTag("t", to: id) }
        #expect(throws: CoreError.notFound) { try s.move(id, to: .archive) }
        #expect(throws: CoreError.notFound) { try s.remind(id, at: "2099-01-01T09:00") }
        #expect(throws: CoreError.emptyNote) { try s.create("  ") }
    }

    @Test func aFailureIsRetriedAndThenShown() throws {
        let id = try s.create(nil, files: [.init(kind: .image, path: "x.png")])
        let first = try claim()
        try s.fail(first, "crash", retry: true)
        #expect(try s.item(id).jobStatus == .pending && s.claim() == nil, "it waits for its time")
        #expect(try #require(try s.nextRetry()).timeIntervalSinceNow > 5)
        let other = try s.create("next")
        #expect(try claim().item == other, "a retry does not hold up the others")
        let later = Date.now.addingTimeInterval(11)
        let second = try #require(try s.claim(now: later))
        #expect(second.attempts == 1)
        try s.fail(second, "bad output", retry: false)
        #expect(try s.item(id).jobStatus == .failed && s.item(id).jobError == "bad output")
        try s.requeue("something else")
        #expect(try s.claim(now: later) == nil)
        try s.requeue("bad output")
        #expect(try s.item(id).jobError == nil && s.claim()?.item == id)
    }

    @Test func aNoteThatEndsTheAppIsGivenUp() throws {
        let id = try s.create("x")
        var last: Job?
        for _ in 0..<3 {
            last = try claim()
            try s.recover() // the app was ended and starts again
        }
        #expect(try s.claim() == nil && s.item(id).jobError == "interrupted")
        #expect(throws: CoreError.notFound) { try s.complete(try #require(last), card("late")) }
        try s.redo(id)
        #expect(try s.claim() != nil, "the user may insist")
    }

    @Test func theOriginalTextBecomesAnAttachmentWhenTheModelChangesIt() throws {
        let words = "зуб болит, в среду в 16 стоматолог"
        let id = try s.create(words)
        #expect(try s.item(id).text == words && s.item(id).preview == "", "the title says it all")
        try s.complete(try claim(), card("Стоматолог", ""))
        #expect(try s.item(id).text == words && s.item(id).attachments.isEmpty, "only a title")
        try s.redo(id)
        try s.complete(try claim(), card("Стоматолог"))
        let item = try s.item(id)
        #expect(item.text == "desc" && item.attachments.map(\.kind) == [.original] && item.attachments[0].text == words)
        #expect(try find("болит") == 1)
    }

    @Test func severalAttachmentsOfOneNote() throws {
        let id = try s.create("купить билеты", files: [.init(kind: .audio, path: "a.wav", text: "купить билеты"), .init(kind: .image, path: "1.png")])
        let old = try claim()
        #expect(old.ownWords == "купить билеты", "not twice")
        let second = try s.attach(.init(kind: .image, path: "2.png"), to: id)
        #expect(throws: CoreError.notFound) { try s.complete(old, card("made without the second picture")) }
        #expect(try claim().attachments.compactMap(\.path) == ["a.wav", "1.png", "2.png"])
        try s.setText(of: second, to: "рейс 4471")
        #expect(try find("4471") == 1)
        #expect(try s.detach(second) == "2.png")
        #expect(try find("4471") == 0)
        #expect(throws: CoreError.notFound) { try s.detach(second) }
        #expect(try s.delete(id) == ["a.wav", "1.png"])
    }

    @Test func whatWasSaidIsTheUsersText() throws {
        let id = try s.create("срочно", files: [.init(kind: .audio, path: "a.wav"), .init(kind: .image, path: "a.png")])
        let files = try claim().attachments
        try s.setText(of: files[0].id, to: "позвонить Анне")
        #expect(try s.item(id).text == "срочно\n\nпозвонить Анне")
        _ = try s.detach(files[1].id)
        #expect(try s.item(id).attachments[0].inText == false, "a picture has none of the user's words")
        // An edit makes no second text, and the words stay without the recording.
        try s.set(.text, of: id, to: "срочно позвонить Ане")
        #expect(try s.item(id).attachments.count == 1)
        _ = try s.detach(files[0].id)
        #expect(try s.item(id).text == "срочно позвонить Ане")
        try s.redo(id)
        #expect(try claim().ownWords == "срочно позвонить Ане")

        let spoken = try s.create(nil, files: [.init(kind: .audio, path: "b.wav")])
        let recording = try claim().attachments[0].id
        try s.setText(of: recording, to: "купить хлеб")
        _ = try s.detach(recording)
        #expect(try s.item(spoken).text == "купить хлеб")
    }

    @Test func placesAreKeptApart() throws {
        let home = try s.setFolder(name: " Home ")
        let milk = try s.create("купить молоко", in: home.place), bread = try s.create("купить хлеб")
        try s.remind(milk, at: "2099-01-01T09:00")
        #expect(try s.items(in: .stack, query: "купить").map(\.id) == [bread] && s.items(in: home.place).map(\.id) == [milk])
        #expect(try s.itemsToRemind().count == 1)
        try s.move(milk, to: .archive)
        #expect(try s.itemsToRemind().isEmpty, "silent in the archive")
        #expect(try find("молоко", in: .archive) == 1 && find("молоко") == 0)
        try s.move(bread, to: .archive)
        #expect(try s.items(in: .archive).map(\.id) == [bread, milk], "the last one first")
        try s.move(milk, to: .stack)
        #expect(try s.item(milk).place == .stack && s.itemsToRemind().count == 1)
    }

    @Test func foldersAreNamedOnceAndGiveTheirNotesBack() throws {
        let work = try s.setFolder(name: "Работа")
        for bad in ["работа", " ", String(repeating: "x", count: 41)] { #expect(throws: CoreError.badFolder) { try s.setFolder(name: bad) } }
        try s.setFolder(name: "Дом")
        try s.setFolder(work.id, name: "работа 2")
        #expect(try s.folders().map(\.name) == ["Дом", "работа 2"])
        let id = try s.create("x", in: work.place)
        try s.deleteFolder(work.id)
        #expect(try s.item(id).place == .stack && s.folders().count == 1)
        #expect(throws: CoreError.notFound) { try s.deleteFolder(work.id) }
        // Deleted while the window for a note was open.
        #expect(try s.item(try s.create("y", in: work.place)).place == .stack)
        try s.move(id, to: work.place)
        #expect(try s.item(id).place == .stack)
    }

    @Test func remindersAreSetReplacedAndRemoved() throws {
        let id = try s.create("a")
        #expect(throws: CoreError.passed) { try s.remind(id, at: "2020-01-01T09:00") }
        #expect(throws: CoreError.badTime) { try s.remind(id, at: "soon") }
        try s.remind(id, at: "2099-01-01T09:00")
        let daily = Repeat(every: 1, unit: .day)
        try s.remind(id, at: "2020-01-01T09:00", repeating: daily)
        let reminder = try #require(try s.item(id).reminder)
        #expect(reminder.start == "2020-01-01T09:00" && reminder.repeat == daily && reminder.nextAt! > .now)
        let planned = Planned.all(for: try s.itemsToRemind())
        #expect(planned.count == 60 && planned.allSatisfy { $0.key.hasPrefix(id) && $0.value.title == "a" })
        #expect(try s.remind(id, as: Spoken(words: "x", when: .delay, amount: 1, unit: .hour)) == false, "there is one already")
        // A frequent one does not crowd out the others.
        try s.remind(id, at: "2020-01-01T09:00", repeating: Repeat(every: 1, unit: .minute))
        let far = try s.create("far")
        try s.remind(far, at: "2099-01-01T09:00")
        let mixed = Planned.all(for: try s.itemsToRemind())
        #expect(mixed.count == 60 && mixed.count { $0.value.title == "far" } == 1)
        try s.removeReminder(of: id)
        #expect(try s.item(id).reminder == nil)

        // "In 5 minutes", but the queue took ten.
        let late = try s.create("b", at: .now.addingTimeInterval(-600))
        #expect(try s.remind(late, as: Spoken(words: "x", when: .delay, amount: 5, unit: .minute)))
        #expect(1...70 ~= (try #require(try s.item(late).reminder?.nextAt)).timeIntervalSinceNow)
    }

    @Test func anotherProcessCanWriteAndIsNoticed() async throws {
        let other = try Storage(file)
        let id = try s.create("x")
        let before = try s.dataVersion()
        #expect(try s.dataVersion() == before)
        try other.addTag("Агент", to: id)
        #expect(try s.dataVersion() != before)
        // Both at once: each waits for the other instead of failing.
        try await withThrowingTaskGroup { group in
            for (n, store) in [s, other].enumerated() {
                group.addTask { for i in 0..<20 { try store.addTag("\(n)-\(i)", to: id) } }
            }
            try await group.waitForAll()
        }
        #expect(try s.item(id).tags.count == 41)
    }
}

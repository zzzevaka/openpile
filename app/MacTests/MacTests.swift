import AppKit
import Carbon.HIToolbox
import SwiftUI
import Testing
@testable import OpenPile

@MainActor
struct MacTests {
    @Test func hotkeysAreKeptAndCanBeTurnedOff() throws {
        let name = "test.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let hotkeys = Hotkeys(defaults: defaults)
        #expect(hotkeys.areStandard && hotkeys.keys.count == 4)
        let unusual = Hotkey(kVK_F19, controlKey | optionKey | shiftKey)
        #expect(hotkeys.set(.note, to: unusual) == nil)
        #expect(hotkeys.set(.record, to: nil) == nil)
        #expect(hotkeys.set(.screenshot, to: unusual) != nil, "taken")

        let later = Hotkeys(defaults: defaults)
        #expect(later.keys[.note] == unusual && later.keys[.record] == nil)
        #expect(later.keys[.screenshot] == Hotkeys.Action.screenshot.standard)
        later.reset()
        #expect(Hotkeys(defaults: defaults).areStandard)
        later.pause()
    }

    @Test func hotkeysThatGetInTheWayAreRefused() {
        #expect(Hotkey(kVK_ANSI_N, 0).problem != nil)
        #expect(Hotkey(kVK_ANSI_N, shiftKey).problem != nil)
        #expect(Hotkey(kVK_ANSI_C, cmdKey).problem != nil)
        #expect(Hotkey(kVK_ANSI_N, cmdKey | shiftKey).problem == nil)
        #expect(Hotkey(kVK_F6, 0).problem == nil)
        #expect(Hotkey(kVK_F6, 0).label == "F6")
        #expect(Hotkey(kVK_Space).label == "⌃⌥Space")
        #expect(Hotkey(kVK_Space).shortcut == KeyboardShortcut(.space, modifiers: [.control, .option]))
        #expect(Hotkey(kVK_ANSI_T).shortcut?.key == "t")
    }

    @Test func theWindowComesToTheUser() {
        let window = NSWindow(contentViewController: NSHostingController(rootView: Text("x").background(OnThisDesktop())))
        window.isReleasedWhenClosed = false
        window.layoutIfNeeded()
        #expect(window.collectionBehavior.contains(.moveToActiveSpace))
    }

    @Test func theCommandIsLinkedWhereItIsAllowed() throws {
        let files = FileManager.default, base = URL.temporaryDirectory.appending(path: UUID().uuidString)
        let closed = base.appending(path: "closed"), open = base.appending(path: "it's open")
        for folder in [closed, open] { try files.createDirectory(at: folder, withIntermediateDirectories: true) }
        try files.setAttributes([.posixPermissions: 0o555], ofItemAtPath: closed.path)
        let app = URL(filePath: "/Applications/OpenPile.app/Contents/MacOS/openpile"), old = URL(filePath: "/Applications/Old.app/Contents/MacOS/openpile")
        let link = open.appending(path: "openpile")
        func target() throws -> String { try files.destinationOfSymbolicLink(atPath: link.path) }
        #expect(!ShellCommand.link(to: app, in: [closed, base.appending(path: "none")]))
        #expect(try ShellCommand.link(to: old, in: [closed, open]) && target() == old.path)
        #expect(try ShellCommand.link(to: app, in: [closed, open]) && target() == app.path, "the app has moved")
        #expect(ShellCommand.link(to: app, in: [closed, open]), "it is there already")
        // What belongs to others stays.
        try files.removeItem(at: link)
        try Data("other".utf8).write(to: link)
        #expect(try !ShellCommand.link(to: app, in: [open]) && String(contentsOf: link, encoding: .utf8) == "other")
        // What an administrator runs.
        let new = open.appending(path: "new")
        let shell = try Process.run(URL(filePath: "/bin/sh"), arguments: ["-c", ShellCommand.script(for: app, in: new)])
        shell.waitUntilExit()
        #expect(try files.destinationOfSymbolicLink(atPath: new.appending(path: "openpile").path) == app.path)
    }

    @Test func anAgentTakesATaskByTagAndMarksIt() throws {
        let storage = try Storage(URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite"))
        let tool = CommandLineTool(storage: storage, files: URL(filePath: "/files"))
        let build = try storage.create("fix the build", files: [.init(kind: .image, path: "a.png")]), milk = try storage.create("buy milk")
        try storage.addTag("Agent", to: build)
        func list(_ options: String...) throws -> CommandLineTool.List { try #require(try tool.answer(["list"] + options) as? CommandLineTool.List) }
        func note(_ arguments: String...) throws -> CommandLineTool.Note { try #require(try tool.answer(arguments) as? CommandLineTool.Note) }
        #expect(try list().notes.map(\.id) == [milk, build] && list("--limit", "1").moreAvailable)
        #expect(try list("--tag", "agent").notes.map(\.id) == [build] && list("--query", "milk").notes.map(\.id) == [milk])
        try storage.move(milk, to: try storage.setFolder(name: "Home").place)
        #expect(try list("--folder", "home").notes.map(\.id) == [milk] && note("show", milk).folder == "Home")
        #expect(try note("show", build).attachments[0].file == "/files/a.png")
        #expect(try note("untag", build, "#agent").tags.isEmpty && note("tag", build, "done").tags == ["done"])
        #expect(try note("comment", build, "on it").comments.map(\.author) == ["agent"])
        let reply = try note("comment", build, "which branch?", "--author", "Claude").comments
        #expect(reply.map(\.author) == ["agent", "Claude"] && reply[1].text == "which branch?")
        #expect(try note("uncomment", build, reply[0].id).comments.map(\.text) == ["which branch?"])
        // A locked folder is not there for the command line, nor its notes and their tags.
        let secret = try storage.setFolder(name: "Secret")
        let hidden = try storage.create("salary", in: secret.place)
        try storage.addTag("money", to: hidden)
        try storage.lockFolder(secret.id, true)
        #expect(try (tool.answer(["folders"]) as? [String]) == ["Home"])
        #expect(try (tool.answer(["tags"]) as? [CommandLineTool.TagCount])?.contains { $0.name == "money" } == false)
        for wrong in [["show", hidden], ["tag", hidden, "x"], ["comment", hidden, "x"], ["untag", hidden, "money"], ["list", "--folder", "secret"]] {
            #expect(throws: (any Error).self, "\(wrong)") { try tool.answer(wrong) }
        }
        #expect(try storage.item(hidden).tags.map(\.name) == ["money"] && storage.item(hidden).comments.isEmpty, "nothing was changed")
        try storage.lockFolder(secret.id, false)
        #expect(try note("show", hidden).folder == "Secret")
        for wrong in [["show", "x"], ["untag", build, "no"], ["list", "--folder", "shelf"], ["list", "--tag"], ["mcp"],
                      ["comment", build, " "], ["comment", build, "x", "--by", "me"], ["comment", build, "x", "--author", " "], ["uncomment", build, "none"]] {
            #expect(throws: (any Error).self, "\(wrong)") { try tool.answer(wrong) }
        }
    }
}

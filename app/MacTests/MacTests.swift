import AppKit
import Carbon.HIToolbox
import SwiftUI
import Testing
@testable import PutOnStack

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
        for wrong in [["show", "x"], ["untag", build, "no"], ["list", "--folder", "shelf"], ["list", "--tag"], ["mcp"]] {
            #expect(throws: (any Error).self, "\(wrong)") { try tool.answer(wrong) }
        }
    }
}

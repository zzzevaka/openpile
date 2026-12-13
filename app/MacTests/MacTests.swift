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
}

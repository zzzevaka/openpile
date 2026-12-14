import AppKit
import Carbon.HIToolbox
import SwiftUI

/// One combination of keys, as Carbon wants it.
struct Hotkey: Codable, Hashable {
    var key: UInt32
    var modifiers: UInt32

    init(_ key: Int, _ modifiers: Int = controlKey | optionKey) {
        (self.key, self.modifiers) = (UInt32(key), UInt32(modifiers))
    }

    init(_ event: NSEvent) {
        var modifiers = 0
        for (flag, carbon) in Self.flags where event.modifierFlags.contains(flag) { modifiers |= carbon }
        self.init(Int(event.keyCode), modifiers)
    }

    private static let flags: [(NSEvent.ModifierFlags, Int)] = [(.control, controlKey), (.option, optionKey), (.shift, shiftKey), (.command, cmdKey)]
    private static let symbols = [(controlKey, "⌃"), (optionKey, "⌥"), (shiftKey, "⇧"), (cmdKey, "⌘")]
    private static let functionKeys = [
        kVK_F1, kVK_F2, kVK_F3, kVK_F4, kVK_F5, kVK_F6, kVK_F7, kVK_F8, kVK_F9, kVK_F10,
        kVK_F11, kVK_F12, kVK_F13, kVK_F14, kVK_F15, kVK_F16, kVK_F17, kVK_F18, kVK_F19, kVK_F20,
    ]
    private static let names = [
        kVK_Space: "Space", kVK_Return: "↩", kVK_Tab: "⇥", kVK_Delete: "⌫", kVK_ForwardDelete: "⌦", kVK_Escape: "⎋",
        kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓",
        kVK_Home: "↖", kVK_End: "↘", kVK_PageUp: "⇞", kVK_PageDown: "⇟",
    ]

    private var functionKey: Int? { Self.functionKeys.firstIndex(of: Int(key)).map { $0 + 1 } }

    /// "⌃⌥T"
    var label: String {
        Self.symbols.filter { modifiers & UInt32($0.0) != 0 }.map(\.1).joined()
            + (Self.names[Int(key)] ?? functionKey.map { "F\($0)" } ?? letter.uppercased())
    }

    /// For a menu, which shows it beside the title. Nil if a menu cannot.
    var shortcut: KeyboardShortcut? {
        let special: [Int: KeyEquivalent] = [
            kVK_Space: .space, kVK_Return: .return, kVK_Tab: .tab, kVK_Delete: .delete, kVK_ForwardDelete: .deleteForward, kVK_Escape: .escape,
            kVK_LeftArrow: .leftArrow, kVK_RightArrow: .rightArrow, kVK_UpArrow: .upArrow, kVK_DownArrow: .downArrow,
            kVK_Home: .home, kVK_End: .end, kVK_PageUp: .pageUp, kVK_PageDown: .pageDown,
        ]
        let function = functionKey.flatMap { UnicodeScalar(NSF1FunctionKey + $0 - 1) }.map { KeyEquivalent(Character($0)) }
        guard let key = special[Int(key)] ?? function ?? letter.lowercased().first.map({ KeyEquivalent($0) }) else { return nil }
        var held: SwiftUI.EventModifiers = []
        for (carbon, one) in [(controlKey, SwiftUI.EventModifiers.control), (optionKey, .option), (shiftKey, .shift), (cmdKey, .command)]
        where modifiers & UInt32(carbon) != 0 { held.insert(one) }
        return KeyboardShortcut(key, modifiers: held)
    }

    /// What the key types in a Latin layout: "⌃⌥Е" would say little to those who switch layouts.
    private var letter: String {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return "?" }
        let data = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue() as Data
        var dead: UInt32 = 0
        var typed = [UniChar](repeating: 0, count: 4)
        var length = 0
        data.withUnsafeBytes { layout in
            _ = UCKeyTranslate(layout.bindMemory(to: UCKeyboardLayout.self).baseAddress, UInt16(key), UInt16(kUCKeyActionDisplay), 0,
                               UInt32(LMGetKbdType()), OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, typed.count, &length, &typed)
        }
        return String(utf16CodeUnits: typed, count: length)
    }

    /// Why it would get in the way, if it would.
    var problem: String? {
        if modifiers & UInt32(controlKey | optionKey | cmdKey) == 0, functionKey == nil {
            return String(localized: "Add Control, Option or Command to the key.") // typing would trigger it
        }
        if modifiers == UInt32(cmdKey) {
            return String(localized: "Command with one key belongs to the apps. Add Control, Option or Shift.")
        }
        return nil
    }
}

/// The system-wide hotkeys, one for each action.
@MainActor @Observable
final class Hotkeys {
    enum Action: String, CaseIterable {
        case note, record, screenshot, stack

        var standard: Hotkey {
            switch self {
            case .note: Hotkey(kVK_ANSI_T)
            case .record: Hotkey(kVK_ANSI_R)
            case .screenshot: Hotkey(kVK_ANSI_S)
            case .stack: Hotkey(kVK_Space)
            }
        }
    }

    /// Without those that are turned off.
    private(set) var keys: [Action: Hotkey] = [:]
    @ObservationIgnored var actions: [Action: @MainActor () -> Void] = [:]
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var registered: [EventHotKeyRef] = []
    @ObservationIgnored private var handler: EventHandlerRef?

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        for action in Action.allCases {
            guard let data = defaults.data(forKey: Self.setting(action)) else { keys[action] = action.standard; continue }
            keys[action] = try? JSONDecoder().decode(Hotkey?.self, from: data)
        }
    }

    private static func setting(_ action: Action) -> String { "hotkey.\(action.rawValue)" }

    var areStandard: Bool { Action.allCases.allSatisfy { keys[$0] == $0.standard } }

    /// Nil turns it off. Returns why a combination cannot be used.
    func set(_ action: Action, to key: Hotkey?) -> String? {
        if let key {
            if let problem = key.problem { return problem }
            if keys.contains(where: { $0.key != action && $0.value == key }) { return String(localized: "This combination is already in use here.") }
            guard let test = Self.register(key, id: 99) else { return String(localized: "The system did not accept this combination. Try another one.") }
            UnregisterEventHotKey(test)
        }
        keys[action] = key
        defaults.set(try? JSONEncoder().encode(key), forKey: Self.setting(action))
        return nil
    }

    func reset() {
        for action in Action.allCases {
            keys[action] = action.standard
            defaults.removeObject(forKey: Self.setting(action))
        }
        listen()
    }

    /// On again after `pause`, or with other keys.
    func listen() {
        pause()
        if handler == nil {
            var pressed = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, event, hotkeys in
                var id = EventHotKeyID()
                GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &id)
                let hotkeys = Unmanaged<Hotkeys>.fromOpaque(hotkeys!).takeUnretainedValue()
                // The one that `set` tries out is none of them.
                if let action = Action.allCases.dropFirst(Int(id.id)).first { MainActor.assumeIsolated { hotkeys.actions[action]?() } }
                return noErr
            }, 1, &pressed, Unmanaged.passUnretained(self).toOpaque(), &handler)
        }
        for (i, action) in Action.allCases.enumerated() {
            if let key = keys[action], let one = Self.register(key, id: UInt32(i)) { registered.append(one) }
        }
    }

    /// While a new one is being chosen: pressing an existing combination must reach the settings.
    func pause() {
        registered.forEach { UnregisterEventHotKey($0) }
        registered = []
    }

    private static func register(_ key: Hotkey, id: UInt32) -> EventHotKeyRef? {
        var one: EventHotKeyRef?
        let signature = OSType(0x504F_5348) // POSH
        guard RegisterEventHotKey(key.key, key.modifiers, EventHotKeyID(signature: signature, id: id), GetApplicationEventTarget(), 0, &one) == noErr
        else { return nil }
        return one
    }
}

import SwiftUI

struct SettingsView: View {
    @Environment(AppController.self) private var app
    @State private var choosing: Hotkeys.Action?
    @State private var problem: String?
    @State private var keyboard: Any?
    @State private var language = Language.chosen
    @State private var hasCommand = ShellCommand.install()
    @State private var commandProblem: String?

    var body: some View {
        Form {
            Picker("Language", selection: $language) {
                Text("As the system").tag(Language?.none)
                ForEach(Language.allCases, id: \.self) { Text(verbatim: $0.name).tag(Language?.some($0)) }
            }
            .onChange(of: language) { Language.choose(language) }
            LockToggle()
            Section {
                ForEach(Hotkeys.Action.allCases, id: \.self) { action in
                    LabeledContent(action.label) {
                        Button { choosing == action ? stop() : choose(action) } label: {
                            Text(choosing == action ? String(localized: "Press the keys…") : app.hotkeys.keys[action]?.label ?? String(localized: "off"))
                                .frame(minWidth: 110)
                        }
                    }
                }
            } header: {
                Text("Hotkeys")
            } footer: {
                VStack(alignment: .leading, spacing: 6) {
                    if let problem { Text(problem).foregroundStyle(.red) }
                    if choosing != nil { Text("Esc: cancel, ⌫: turn off") }
                    if !app.hotkeys.areStandard, choosing == nil { Button("Reset to defaults") { app.hotkeys.reset() } }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            // Only where it could not be done without a password.
            if !hasCommand {
                Section {
                    LabeledContent("Command openpile in the Terminal") {
                        Button("Install…") {
                            commandProblem = ShellCommand.installAsAdministrator()
                            hasCommand = ShellCommand.install()
                        }
                    }
                } footer: {
                    if let commandProblem { Text(commandProblem).foregroundStyle(.red).frame(maxWidth: .infinity, alignment: .leading) }
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 440)
        .fixedSize(horizontal: false, vertical: true)
        .background(OnThisDesktop())
        .onAppear { NSApp.activate() }
        .onDisappear { stop() }
        // Nobody chooses a hotkey from another app.
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didResignKeyNotification)) { _ in stop() }
    }

    private func choose(_ action: Hotkeys.Action) {
        stop()
        (choosing, problem) = (action, nil)
        app.hotkeys.pause()
        keyboard = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let key = Hotkey(event)
            if key.modifiers == 0, event.keyCode == 53 { // Esc
                stop()
            } else {
                let off = key.modifiers == 0 && event.keyCode == 51 // ⌫
                problem = app.hotkeys.set(action, to: off ? nil : key)
                stop()
            }
            return nil
        }
    }

    private func stop() {
        guard choosing != nil else { return }
        if let keyboard { NSEvent.removeMonitor(keyboard) }
        (choosing, keyboard) = (nil, nil)
        app.hotkeys.listen()
    }
}

extension Hotkeys.Action {
    var label: LocalizedStringKey {
        switch self {
        case .note: "New note"
        case .record: "Record voice"
        case .screenshot: "Screenshot of a part of the screen"
        case .stack: "Show the stack"
        }
    }
}

/// The language of the app. On the iPhone, the system's settings have it.
enum Language: String, CaseIterable {
    case en, ru, es

    /// In itself.
    var name: String { ["en": "English", "ru": "Русский", "es": "Español"][rawValue]! }

    private static let key = "AppleLanguages"

    /// Nil: as the system.
    static var chosen: Language? {
        let own = UserDefaults.standard.persistentDomain(forName: Bundle.main.bundleIdentifier ?? "")?[key] as? [String]
        return own?.first.flatMap { Language(rawValue: String($0.prefix(2))) }
    }

    /// The system reads it when an app starts.
    @MainActor static func choose(_ language: Language?) {
        guard language != chosen else { return }
        if let language { UserDefaults.standard.set([language.rawValue], forKey: key) } else { UserDefaults.standard.removeObject(forKey: key) }
        Screenshot.restart()
    }
}

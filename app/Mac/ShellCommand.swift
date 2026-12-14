import Foundation

/// `openpile` in the Terminal without its whole path: a link to the app in a folder where shells look.
/// An app that is dragged to its place has no installer, so the app makes the link when it starts.
enum ShellCommand {
    /// The second is Homebrew's. The first usually belongs to the system, then it takes a password.
    static let folders = [URL(filePath: "/usr/local/bin"), URL(filePath: "/opt/homebrew/bin")]

    private static let program = Bundle.main.executableURL!

    /// Not for a copy that is only tried out, from the DMG or fresh from Xcode: it will be gone.
    private static var isInstalled: Bool {
        [URL(filePath: "/Applications"), URL.homeDirectory.appending(path: "Applications")].contains { program.path.hasPrefix($0.path + "/") }
    }

    /// Whether there is nothing left to do.
    @discardableResult
    static func install() -> Bool {
        #if STORE
        true // in its sandbox the app cannot
        #else
        !isInstalled || link(to: program, in: folders)
        #endif
    }

    /// Puts the link into the first folder that allows it, unless one of them has it already.
    static func link(to program: URL, in folders: [URL]) -> Bool {
        let links = folders.map { $0.appending(path: "openpile") }
        if links.contains(where: { target(of: $0) == program.path }) { return true }
        return links.contains { link in
            guard isFree(link) else { return false }
            // Of a copy that was somewhere else.
            if target(of: link) != nil { try? FileManager.default.removeItem(at: link) }
            return (try? FileManager.default.createSymbolicLink(at: link, withDestinationURL: program)) != nil
        }
    }

    /// Asks for an administrator's password, in a window of the system. Returns what went wrong, if it was not the user's wish.
    @MainActor static func installAsAdministrator() -> String? {
        guard isFree(folders[0].appending(path: "openpile")) else { return String(localized: "Another program has this name") }
        let text = script(for: program, in: folders[0]).replacing("\\", with: "\\\\").replacing("\"", with: "\\\"")
        var error: NSDictionary?
        NSAppleScript(source: "do shell script \"\(text)\" with administrator privileges")?.executeAndReturnError(&error)
        guard let error, error[NSAppleScript.errorNumber] as? Int != -128 else { return nil } // canceled
        return error[NSAppleScript.errorMessage] as? String ?? ""
    }

    static func script(for program: URL, in folder: URL) -> String {
        func quoted(_ url: URL) -> String { "'" + url.path.replacing("'", with: "'\\''") + "'" }
        return "/bin/mkdir -p \(quoted(folder)) && /bin/ln -sfh \(quoted(program)) \(quoted(folder.appending(path: "openpile")))"
    }

    private static func target(of link: URL) -> String? { try? FileManager.default.destinationOfSymbolicLink(atPath: link.path) }

    /// Nothing is there, or a link to this app wherever it was. What belongs to others stays.
    private static func isFree(_ link: URL) -> Bool {
        if let target = target(of: link) { return target.hasSuffix(".app/Contents/MacOS/openpile") }
        return !FileManager.default.fileExists(atPath: link.path)
    }
}

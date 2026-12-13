import Foundation
import Observation

/// What the app shows as soon as it is open.
enum Launch: String {
    case note, voice, picture

    /// For the widgets, which are links.
    var url: URL { URL(string: "putonstack://\(rawValue)")! }
    init?(url: URL) { self.init(rawValue: url.host() ?? "") }
}

@MainActor @Observable
final class Launcher {
    static let shared = Launcher()
    var pending: Launch?
}

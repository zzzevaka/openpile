import AppKit

/// The system's own window about the app: icon, name, version and build, and below them links.
@MainActor
enum About {
    static func show() {
        NSApp.activate()
        NSApp.orderFrontStandardAboutPanel(options: [.credits: credits])
    }

    static var credits: NSAttributedString {
        let repository = URL(string: "https://github.com/zzzevaka/openpile")!
        let links: [(String, URL?)] = [
            ("GitHub", repository),
            (String(localized: "MIT license"), repository.appending(path: "blob/main/LICENSE")),
            (String(localized: "Privacy policy"), repository.appending(path: "blob/main/docs/PRIVACY.md")),
            // Of what the app contains.
            (String(localized: "Other licenses"), Bundle.main.url(forResource: "Licenses", withExtension: "txt")),
        ]
        let middle = NSMutableParagraphStyle()
        (middle.alignment, middle.lineSpacing) = (.center, 4)
        let text = NSMutableAttributedString()
        for case (let name, let url?) in links {
            if text.length > 0 { text.append(NSAttributedString(string: "\n")) }
            text.append(NSAttributedString(string: name, attributes: [.link: url]))
        }
        text.addAttributes([.paragraphStyle: middle, .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)], range: NSRange(location: 0, length: text.length))
        return text
    }
}

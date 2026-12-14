import SwiftUI

/// What the app still needs and how to get it. Nothing when everything is there.
struct Missing: View {
    @Environment(\.openURL) private var openURL

    var body: some View {
        if let problem = AppleModel.problem {
            Banner(title: "No titles, tags and reminders yet", symbol: "sparkles") {
                switch problem {
                case .downloading:
                    Text("Apple Intelligence is still being downloaded. Keep the device on Wi-Fi and charging.")
                case .unsupportedDevice:
                    Text("They need Apple Intelligence, which this device does not have.")
                case .off:
                    Text("Turn on Apple Intelligence in Settings → Apple Intelligence & Siri. No switch there? Set the language of Siri to that of the system.")
                    settings
                case .language(let name):
                    Text("They need Apple Intelligence, which does not work in \(name). Set the system and Siri to English, then turn it on in Settings → Apple Intelligence & Siri.")
                    settings
                }
            }
        }
    }

    private var settings: some View {
        Button("Open Settings") { openURL(Self.page) }.buttonStyle(.bordered)
    }

    #if os(macOS)
    private static let page = URL(string: "x-apple.systempreferences:com.apple.Siri-Settings.extension")!
    #else
    /// Apps can only open their own page there.
    private static let page = URL(string: UIApplication.openSettingsURLString)!
    #endif
}

private struct Banner<Content: View>: View {
    let title: LocalizedStringKey
    let symbol: String
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: symbol).font(.headline)
            content.font(.subheadline)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 6)
        .listRowBackground(Color.orange.opacity(0.12))
    }
}

import SwiftUI

/// What the app still needs and how to get it. Nothing when everything is there.
struct Missing: View {
    @Environment(\.openURL) private var openURL

    var body: some View {
        if let problem = AppleModel.problem {
            Banner(title: "No titles, tags and reminders yet", symbol: "sparkles") {
                switch problem {
                case .downloading:
                    Text("The iPhone is still downloading Apple Intelligence. Keep it on Wi-Fi and charging.")
                case .unsupportedDevice:
                    Text("They need Apple Intelligence, which this iPhone does not have.")
                case .off:
                    Text("Turn on Apple Intelligence in Settings → Apple Intelligence & Siri. No switch there? Set the language of Siri to that of the iPhone.")
                    settings
                case .language(let name):
                    Text("They need Apple Intelligence, which does not work in \(name). Set the iPhone (Settings → General → Language & Region) and Siri to English, then turn it on in Settings → Apple Intelligence & Siri.")
                    settings
                }
            }
        }
    }

    /// Apps can only open their own page there.
    private var settings: some View {
        Button("Open Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }.buttonStyle(.bordered)
    }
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

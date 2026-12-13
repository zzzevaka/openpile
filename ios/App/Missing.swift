import SwiftUI

/// What the app still needs and how to get it. Nothing when everything is there.
struct Missing: View {
    /// nil in Settings itself.
    var openSettings: (() -> Void)?
    @Environment(Stack.self) private var stack
    /// Languages that the user does without.
    @AppStorage("languagesWithoutCards") private var ignored = ""
    private let speech = ModelFile.speech
    @Environment(\.openURL) private var openURL

    var body: some View {
        if !speech.isReady {
            Banner(title: "Voice notes are not transcribed yet", symbol: "waveform") {
                Download(model: speech, reason: "Speech recognition runs on the iPhone and has to be downloaded once, on Wi-Fi.")
            }
        }
        if let file = stack.model.file, !file.isReady {
            Banner(title: "No titles, tags and reminders yet", symbol: "sparkles") {
                if stack.model.isTooBig {
                    Text("\(stack.model.name) is probably too big for the memory of this iPhone: the app may close while it works.").foregroundStyle(.red)
                }
                Download(model: file, reason: "\(stack.model.name) runs on the iPhone and has to be downloaded once, on Wi-Fi.")
            }
        }
        if let openSettings, let language = unknownLanguage {
            Banner(title: "No titles, tags and reminders in \(language)", symbol: "character.bubble") {
                Text("Apple Intelligence does not know \(language). You can choose another model for the notes.")
                Button("Choose a model", action: openSettings).buttonStyle(.borderedProminent)
                Button("Not now") { ignored += language + "," }.buttonStyle(.borderless)
            }
        }
        if stack.model == .apple, let problem = AppleModel.problem {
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

    /// Of a note that has no card for that reason.
    private var unknownLanguage: String? {
        guard stack.model == .apple else { return nil }
        let languages = stack.items.lazy.filter(\.lacksCard).compactMap { AppleModel.unknownLanguage(of: $0.words) }
        return languages.first { !ignored.split(separator: ",").map(String.init).contains($0) }
    }

    /// Apps can only open their own page there.
    private var settings: some View {
        Button("Open Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }.buttonStyle(.bordered)
    }
}

struct Download: View {
    let model: ModelFile
    let reason: LocalizedStringKey

    var body: some View {
        if let progress = model.progress {
            if progress > 0 {
                ProgressView(value: progress) { Text("Downloading: \(progress, format: .percent.precision(.fractionLength(0)))") }
            } else {
                Text(model.hasWiFi ? "Starting the download…" : "The download starts when the iPhone is on Wi-Fi.")
            }
        } else {
            if let error = model.error { Text(error).foregroundStyle(.red) }
            Text(reason)
            Button("Download (\(model.size.formatted(.byteCount(style: .file))))") { model.download() }.buttonStyle(.borderedProminent)
        }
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

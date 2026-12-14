import SwiftUI

/// The window for a new note.
struct ComposeView: View {
    @Environment(AppController.self) private var app
    @FocusState private var focused: Bool
    @State private var pasting: Any?

    var body: some View {
        @Bindable var draft = app.draft
        VStack(alignment: .leading, spacing: 12) {
            DraftPlace(draft: draft)
            TextField("What to remember?", text: $draft.text, axis: .vertical)
                .textFieldStyle(.plain).font(.title3).lineLimit(2...14).focused($focused)
                .onSubmit { save() }
            DraftFiles(draft: draft)
            HStack(spacing: 12) {
                DraftSources(draft: draft) {
                    Button { app.screenshot() } label: { SourceIcon(symbol: "camera.viewfinder") }
                        .accessibilityLabel("Take a screenshot").help("Take a screenshot")
                }
                if !draft.recorder.isRecording, !draft.transcribing { Spacer() }
                Button("Cancel") { app.cancel() }
                Button("Save") { save() }.buttonStyle(.borderedProminent).disabled(draft.isEmpty || draft.transcribing)
            }
        }
        .padding(18)
        .frame(width: 520)
        .fixedSize(horizontal: false, vertical: true)
        .background(.regularMaterial, in: .rect(cornerRadius: 20))
        .dropDestination(for: URL.self) { urls, _ in
            let pictures = urls.compactMap { try? Data(contentsOf: $0) }.compactMap(Pictures.file)
            draft.add(pictures)
            return !pictures.isEmpty
        }
        .onAppear {
            focused = true
            pasting = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
                // A picture; text is pasted by the field. Text with a picture of it, as from a spreadsheet, is text.
                guard event.window is FloatingPanel, event.modifierFlags.contains(.command), event.charactersIgnoringModifiers == "v",
                      NSPasteboard.general.string(forType: .string) == nil, let picture = Self.pastedPicture()
                else { return event }
                draft.add([picture])
                return nil
            }
        }
        .onDisappear {
            if let pasting { NSEvent.removeMonitor(pasting) }
            pasting = nil
        }
        .onChange(of: draft.files) { focused = true }
    }

    private func save() {
        if !app.draft.isEmpty, !app.draft.transcribing { app.save() }
    }

    private static func pastedPicture() -> Stack.NewFile? {
        let board = NSPasteboard.general
        return (board.data(forType: .png) ?? board.data(forType: .tiff)).flatMap(Pictures.file)
    }
}

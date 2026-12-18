import AVFoundation
import SwiftUI

/// The window for a new note.
struct ComposeView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    /// What is open; nothing is added to the archive.
    let place: Place
    @State private var draft = Draft()
    @FocusState private var focused: Bool
    @State private var photographing = false
    @State private var cameraIsForbidden = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("What to remember?", text: $draft.text, axis: .vertical).font(.title3).focused($focused)
                    DraftFiles(draft: draft)
                }
                .padding()
            }
            .safeAreaInset(edge: .bottom) { DraftSources(draft: draft) { more }.frame(height: 52).padding() }
            .toolbar {
                ToolbarItem(placement: .principal) { DraftPlace(draft: draft) }
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
            }
        }
        .fullScreenCover(isPresented: $photographing) {
            Camera { photo in
                photographing = false
                guard let photo else { return }
                Task {
                    // Not on the main thread: it is a large picture.
                    let file = await Task.detached { photo.jpegData(compressionQuality: 0.85).flatMap(Pictures.file) }.value
                    if let file { draft.add([file]) }
                }
            }
            .ignoresSafeArea()
        }
        .alert("The camera is not allowed", isPresented: $cameraIsForbidden) {
            Button("Cancel", role: .cancel) {}
            Button("Open Settings") { openMicrophoneSettings() }
        }
        .interactiveDismissDisabled(!draft.isEmpty)
        .onChange(of: draft.files) { focused = true }
        .onAppear {
            focused = true
            draft.place = place == .archive ? .stack : place
        }
        // The camera covers it, too.
        .onDisappear { if !photographing { draft.clear() } }
    }

    @ViewBuilder private var more: some View {
        if Camera.isThere {
            Button {
                // It would show only black.
                if [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .video)) { cameraIsForbidden = true } else { photographing = true }
            } label: { SourceIcon(symbol: "camera") }
                .accessibilityLabel("Take a photo")
        }
        Spacer()
        // Down here, where the thumb is: the top of a large screen is far.
        Button {
            Task {
                if await draft.save(to: stack) { dismiss() }
            }
        } label: { SourceIcon(symbol: "checkmark") }
            .buttonStyle(.borderedProminent)
            .disabled(draft.isEmpty || draft.transcribing)
            .accessibilityLabel("Save")
    }
}

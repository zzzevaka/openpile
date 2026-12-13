import SwiftUI

/// The window for a new note.
struct ComposeView: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    @State private var draft = Draft()
    @FocusState private var focused: Bool

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    TextField("What to remember?", text: $draft.text, axis: .vertical).font(.title3).focused($focused)
                    DraftFiles(draft: draft)
                }
                .padding()
            }
            .safeAreaInset(edge: .bottom) { DraftSources(draft: draft) { Spacer() }.frame(height: 52).padding() }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", systemImage: "checkmark") {
                        Task {
                            await draft.save(to: stack)
                            dismiss()
                        }
                    }
                    .disabled(draft.isEmpty || draft.transcribing)
                }
            }
        }
        .interactiveDismissDisabled(!draft.isEmpty)
        .onChange(of: draft.files) { focused = true }
        .onAppear { focused = true }
        .onDisappear { draft.clear() }
    }
}

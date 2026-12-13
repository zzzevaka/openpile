import SwiftUI

/// The pictures of a note, large: arrow keys go to the others.
struct Viewer: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let item: Item
    @State var shown: String
    @State private var image: CGImage?
    @State private var reading = false

    /// Not `item`'s, which are those of when it was opened.
    private var pictures: [Attachment] { (stack.item(item.id)?.attachments ?? []).filter { $0.kind == .image } }

    var body: some View {
        let pictures = pictures
        let i = pictures.firstIndex { $0.id == shown } ?? 0
        let screen = NSScreen.main?.visibleFrame.size ?? CGSize(width: 1200, height: 800)
        ZStack {
            Color.black
            if let image { Image(decorative: image, scale: 1).resizable().scaledToFit() }
            HStack {
                if i > 0 { go("chevron.left", "Previous", .leftArrow) { shown = pictures[i - 1].id } }
                Spacer()
                if i + 1 < pictures.count { go("chevron.right", "Next", .rightArrow) { shown = pictures[i + 1].id } }
            }
            .padding()
        }
        .frame(width: screen.width * 0.75, height: screen.height * 0.75)
        .overlay(alignment: .top) {
            HStack(spacing: 10) {
                button("xmark", "Close") { dismiss() }.keyboardShortcut(.cancelAction)
                Spacer()
                if pictures.count > 1 { Text(verbatim: "\(i + 1) / \(pictures.count)").monospacedDigit() }
                Spacer()
                if pictures.indices.contains(i) {
                    if let text = pictures[i].text, !text.isEmpty {
                        button("text.viewfinder", "Text from the picture") { reading = true }
                            .popover(isPresented: $reading) {
                                ScrollView { Text(text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding() }
                                    .frame(width: 380, height: 260)
                            }
                    }
                    if let file = stack.url(of: pictures[i]) { ShareLink(item: file).labelStyle(.iconOnly).buttonStyle(.plain).frame(width: 30, height: 30) }
                    button("trash", "Delete picture") { delete(pictures, i) }
                }
            }
            .padding(12)
            .background(LinearGradient(colors: [.black.opacity(0.6), .clear], startPoint: .top, endPoint: .bottom))
        }
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
        .task(id: shown) {
            guard let file = pictures.first(where: { $0.id == shown }).flatMap(stack.url) else { return }
            image = await Pictures.load(file, pixels: 4000)
        }
    }

    private func delete(_ all: [Attachment], _ i: Int) {
        if all.count == 1 { dismiss() } else { shown = all[i == all.count - 1 ? i - 1 : i + 1].id }
        stack.remove(all[i])
    }

    private func button(_ symbol: String, _ label: LocalizedStringKey, action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol).frame(width: 30, height: 30).background(.white.opacity(0.14), in: .circle) }
            .buttonStyle(.plain).accessibilityLabel(label).help(label)
    }

    private func go(_ symbol: String, _ label: LocalizedStringKey, _ key: KeyEquivalent, action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol).font(.title3.bold()).frame(width: 40, height: 40).background(.black.opacity(0.4), in: .circle) }
            .buttonStyle(.plain).accessibilityLabel(label).keyboardShortcut(key, modifiers: [])
    }
}

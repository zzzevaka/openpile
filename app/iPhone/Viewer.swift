import SwiftUI

/// The pictures of a note on the whole screen: swipe between them, pinch or tap twice to zoom.
struct Viewer: View {
    @Environment(Stack.self) private var stack
    @Environment(\.dismiss) private var dismiss
    let item: Item
    @State var shown: String
    @State private var reading = false

    /// Not `item`'s, which are those of when it was opened.
    private var pictures: [Attachment] { (stack.item(item.id)?.attachments ?? []).filter { $0.kind == .image } }

    var body: some View {
        let pictures = pictures
        let current = pictures.first { $0.id == shown }
        NavigationStack {
            TabView(selection: $shown) {
                ForEach(pictures) { ZoomablePicture(file: stack.url(of: $0)).ignoresSafeArea().tag($0.id) }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea()
            .background(.black)
            .navigationTitle(pictures.count > 1 ? "\((pictures.firstIndex { $0.id == shown } ?? 0) + 1) of \(pictures.count)" : "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } }
                if let current {
                    ToolbarItemGroup(placement: .bottomBar) {
                        if let url = stack.url(of: current) { ShareLink(item: url) }
                        Spacer()
                        if let text = current.text, !text.isEmpty {
                            Button("Text from the picture", systemImage: "text.viewfinder") { reading = true }
                            Spacer()
                        }
                        Button("Delete picture", systemImage: "trash", role: .destructive) { delete(current) }
                    }
                }
            }
        }
        .environment(\.colorScheme, .dark)
        .sheet(isPresented: $reading) {
            ScrollView {
                Text(current?.text ?? "").textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(24)
            }
            .presentationDetents([.medium, .large])
        }
    }

    private func delete(_ picture: Attachment) {
        let all = pictures
        guard let i = all.firstIndex(of: picture) else { return }
        if all.count == 1 { dismiss() } else { shown = all[i == all.count - 1 ? i - 1 : i + 1].id }
        stack.remove(picture)
    }
}

/// SwiftUI has no scroll view that zooms.
private struct ZoomablePicture: UIViewRepresentable {
    let file: URL?

    func makeUIView(context: Context) -> ZoomView {
        let view = ZoomView()
        Task { if let file, let image = await Pictures.load(file, pixels: 4000) { view.picture.image = UIImage(cgImage: image) } }
        return view
    }

    func updateUIView(_: ZoomView, context: Context) {}

    final class ZoomView: UIScrollView, UIScrollViewDelegate {
        let picture = UIImageView()
        private var laidOut = CGSize.zero

        init() {
            super.init(frame: .zero)
            delegate = self
            maximumZoomScale = 6
            showsHorizontalScrollIndicator = false
            showsVerticalScrollIndicator = false
            contentInsetAdjustmentBehavior = .never
            picture.contentMode = .scaleAspectFit
            addSubview(picture)
            let twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
            twice.numberOfTapsRequired = 2
            addGestureRecognizer(twice)
        }

        required init?(coder: NSCoder) { nil }

        override func layoutSubviews() {
            super.layoutSubviews()
            guard bounds.size != laidOut else { return }
            laidOut = bounds.size
            zoomScale = 1
            picture.frame = CGRect(origin: .zero, size: bounds.size)
            contentSize = bounds.size
        }

        func viewForZooming(in _: UIScrollView) -> UIView? { picture }

        @objc private func tappedTwice(_ tap: UITapGestureRecognizer) {
            guard zoomScale == 1 else { return setZoomScale(1, animated: true) }
            let at = tap.location(in: picture)
            let size = CGSize(width: bounds.width / 3, height: bounds.height / 3)
            zoom(to: CGRect(origin: CGPoint(x: at.x - size.width / 2, y: at.y - size.height / 2), size: size), animated: true)
        }
    }
}

import UIKit

/// The models for cards and reminders that have been tried with scripts/ios-evals.sh.
/// One of them does all notes.
enum CardModelChoice: String, CaseIterable, Identifiable {
    case apple
    case qwen3VL4B = "qwen3-vl-4b"

    var id: Self { self }

    var name: String {
        switch self {
        case .apple: "Apple Intelligence"
        case .qwen3VL4B: "Qwen3-VL 4B"
        }
    }

    /// nil: part of the system.
    @MainActor var file: ModelFile? {
        switch self {
        case .apple: nil
        case .qwen3VL4B: .qwen3VL4B
        }
    }

    /// `Model` in crates/mobile.
    var family: String { self == .apple ? "apple" : "qwen" }

    @MainActor var isReady: Bool { file?.isReady ?? AppleModel.isReady }

    /// llama.cpp needs the GPU, which an app in the background does not get. Notes wait then.
    @MainActor var canRunNow: Bool { self == .apple || UIApplication.shared.applicationState != .background }
}

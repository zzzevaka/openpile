import UIKit

/// The models for cards and reminders. One of them does all notes. Of the sample reminders
/// (scripts/ios-evals.sh reminders) the 4B gets 70 of 70 right and the 2B 58; the 8B has not been tried.
enum CardModelChoice: String, CaseIterable, Identifiable {
    case apple
    case qwen3VL2B = "qwen3-vl-2b"
    case qwen3VL4B = "qwen3-vl-4b"
    case qwen3VL8B = "qwen3-vl-8b"

    var id: Self { self }

    var name: String {
        switch self {
        case .apple: "Apple Intelligence"
        case .qwen3VL2B: "Qwen3-VL 2B"
        case .qwen3VL4B: "Qwen3-VL 4B"
        case .qwen3VL8B: "Qwen3-VL 8B"
        }
    }

    /// nil: part of the system.
    @MainActor var file: ModelFile? {
        switch self {
        case .apple: nil
        case .qwen3VL2B: .qwen3VL2B
        case .qwen3VL4B: .qwen3VL4B
        case .qwen3VL8B: .qwen3VL8B
        }
    }

    /// iOS gives an app about half of the memory, and the model is all in it.
    @MainActor var isTooBig: Bool { file.map { UInt64($0.size) > ProcessInfo.processInfo.physicalMemory / 2 } ?? false }

    /// `Model` in crates/mobile.
    var family: String { self == .apple ? "apple" : "qwen" }

    @MainActor var isReady: Bool { file?.isReady ?? AppleModel.isReady }

    /// llama.cpp needs the GPU, which an app in the background does not get. Notes wait then.
    @MainActor var canRunNow: Bool { self == .apple || UIApplication.shared.applicationState != .background }
}

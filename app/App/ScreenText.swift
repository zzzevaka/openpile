import Foundation
import Vision

enum ScreenText {
    /// The lines of text in a picture, from top to bottom.
    static func read(_ picture: URL) async throws -> String {
        var request = RecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        return try await request.perform(on: picture).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }
}

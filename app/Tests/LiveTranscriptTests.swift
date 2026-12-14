import Foundation
import Testing
@testable import PutOnStack

@MainActor
struct LiveTranscriptTests {
    /// Speech is a loud tone here, with a little noise in the pauses.
    func sound(_ parts: (seconds: Double, loud: Bool)...) -> [Float] {
        parts.flatMap { seconds, loud in
            (0..<Int(seconds * Double(Speech.rate))).map { i in (loud ? 0.2 : 0.0005) * sin(Float(i) * 0.1) }
        }
    }

    func seconds(_ samples: Int?) -> Double? { samples.map { Double($0) / Double(Speech.rate) } }

    @Test func phrasesEndInPauses() throws {
        #expect(Phrase.end(sound((3, true))) == nil, "too short")
        #expect(Phrase.end(sound((6, true))) == nil, "no pause yet")
        #expect(Phrase.end(sound((5, true), (0.3, false), (2, true))) == nil, "only a breath")
        let end = try #require(seconds(Phrase.end(sound((5, true), (1, false), (2, true)))))
        #expect(5...6 ~= end)
        let last = try #require(seconds(Phrase.end(sound((5, true), (1, false), (5, true), (1, false), (1, true)))))
        #expect(11...12 ~= last, "as much as there is")
        let long = try #require(seconds(Phrase.end(sound((24, true), (0.3, false), (10, true)))))
        #expect(24...24.3 ~= long, "at the quietest place")
    }

    @Test func silenceIsNoSpeech() {
        #expect(!Phrase.hasSpeech(sound((5, false))) && !Phrase.hasSpeech([]) && Phrase.hasSpeech(sound((1, false), (0.5, true))))
    }

    @Test func everythingIsHeardOnce() async throws {
        let all = sound((5, true), (1, false), (6, true), (1, false), (2, true))
        var recorded = 0, heard: [Int] = [], phrases: [String] = [], before: [String] = [], languages: [String?] = []
        let live = LiveTranscript { samples, language, context, _ in
            heard.append(samples.count)
            before.append(context)
            languages.append(language)
            return ("phrase \(samples.count / Speech.rate)", "en")
        } add: { phrases.append($0) }
        let from = { (i: Int) in Array(all[min(i, recorded)..<recorded]) }
        // Half a second more at every look.
        try await live.follow(from) {
            recorded = min(recorded + Speech.rate / 2, all.count)
            return recorded < all.count
        }
        #expect(phrases.count == 2 && !live.tentative.isEmpty)
        try await live.finish(from: from)
        #expect(phrases.count == 3 && live.text == phrases.joined(separator: " ") && live.tentative.isEmpty)
        #expect(before.last == phrases[0...1].joined(separator: " ") && languages.first == .some(nil) && languages.last == "en")
    }
}

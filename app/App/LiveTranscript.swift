import Foundation

/// Turns speech into text while it is still being recorded, phrase by phrase: the recognition gets
/// what was said between two pauses.
@MainActor @Observable
final class LiveTranscript {
    /// What has been said since the last phrase that is done. It may still change.
    private(set) var tentative = ""
    /// All phrases that are done.
    @ObservationIgnored private(set) var text = ""
    @ObservationIgnored private var done = 0
    @ObservationIgnored private var language: String?

    typealias Recognize = (_ samples: [Float], _ language: String?, _ before: String, _ quick: Bool) async throws -> (text: String, language: String)
    @ObservationIgnored private let recognize: Recognize
    /// Gets every phrase when it is done.
    @ObservationIgnored private let add: (String) -> Void

    init(recognize: @escaping Recognize, add: @escaping (String) -> Void) {
        (self.recognize, self.add) = (recognize, add)
    }

    /// Until `isRunning` says no. `samples`: those from an index on.
    func follow(_ samples: (Int) -> [Float], while isRunning: () -> Bool) async throws {
        var seen = 0
        /// Seconds that the recognition took last time.
        var cost = 0.0
        while isRunning() {
            let new = samples(done)
            if let end = Phrase.end(new) {
                try await finish(Array(new[..<end]))
                seen = 0
            } else if Double(new.count - seen) > Double(Speech.rate) * max(1, 1.5 * cost), Phrase.hasSpeech(new) {
                // Less often where it is slow: it holds up the phrases.
                let started = ContinuousClock.now
                let heard = try await recognize(new, language, context, true)
                learn(heard.language, from: new)
                cost = (ContinuousClock.now - started) / .seconds(1)
                if isRunning() { tentative = heard.text }
                seen = new.count
            } else {
                try await Task.sleep(for: .milliseconds(150))
            }
        }
    }

    /// After the recording has ended: what is not done yet.
    func finish(from samples: (Int) -> [Float]) async throws {
        while case let rest = samples(done), !rest.isEmpty { try await finish(Array(rest[..<(Phrase.end(rest) ?? rest.count)])) }
        tentative = ""
    }

    private func finish(_ phrase: [Float]) async throws {
        if Phrase.hasSpeech(phrase) {
            let heard = try await recognize(phrase, language, context, false)
            if !heard.text.isEmpty {
                text += (text.isEmpty ? "" : " ") + heard.text
                add(heard.text)
                learn(heard.language, from: phrase)
            }
        }
        done += phrase.count
        tentative = ""
    }

    /// To find it out takes as long as the recognition. A word or two can be taken for another language.
    private func learn(_ heard: String, from samples: [Float]) {
        if samples.count > 3 * Speech.rate { language = heard }
    }

    /// The end of what is there, for names and for where sentences begin.
    private var context: String { String(text.suffix(200)) }
}

/// Where the speech in a recording can be cut.
enum Phrase {
    private static let frame = Speech.rate / 50
    /// Shorter ones are recognized worse.
    private static let shortest = 4 * 50
    private static let pause = 30
    /// The recognition takes 30 seconds at a time.
    private static let longest = 28 * 50

    /// The loudness of every 20 ms.
    private static func levels(_ samples: [Float]) -> [Float] {
        stride(from: 0, to: samples.count - frame + 1, by: frame).map { at in
            (samples[at..<at + frame].reduce(0) { $0 + $1 * $1 } / Float(frame)).squareRoot()
        }
    }

    /// What is louder is speech: well below the loud parts, but not the noise of a quiet room.
    private static func threshold(_ levels: [Float]) -> Float {
        let loud = levels.sorted()[levels.count * 95 / 100]
        return max(loud * 0.12, 0.002)
    }

    static func hasSpeech(_ samples: [Float]) -> Bool {
        let levels = levels(samples)
        guard !levels.isEmpty else { return false }
        let threshold = threshold(levels)
        return levels.count { $0 > threshold } >= 8
    }

    /// The end of a phrase: the middle of the last pause of more than half a second. Nil if there is
    /// none yet. Speech without a pause is cut at its quietest place before it gets too long.
    static func end(_ samples: [Float]) -> Int? {
        let all = levels(samples)
        guard all.count >= shortest else { return nil }
        let levels = all.prefix(longest)
        let threshold = threshold(Array(levels))
        var quiet = 0, found: Int?
        for (i, level) in levels.enumerated() {
            quiet = level > threshold ? 0 : quiet + 1
            if quiet >= pause, i >= shortest - 1 { found = i + 1 - min(quiet, pause) / 2 }
        }
        if found == nil, all.count >= longest {
            let last = (longest - 8 * 50)..<(longest - 10)
            found = last.min { a, b in levels[a..<a + 10].reduce(0, +) < levels[b..<b + 10].reduce(0, +) }.map { $0 + 5 }
        }
        return found.map { $0 * frame }
    }
}

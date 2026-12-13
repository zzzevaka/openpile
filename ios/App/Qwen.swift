import Foundation
import PosLlama

/// Qwen with llama.cpp, for the languages that Apple's model does not know. In memory only
/// while there is work: on a phone there is no room for it beside speech recognition.
actor Qwen {
    static let shared = Qwen()
    /// Room for the longest prompt, a shortened note and the answer.
    private static let context: Int32 = 4096
    private static let longestAnswer: Int32 = 700

    private var llama: OpaquePointer?
    private var loaded: URL?

    struct Message {
        var role: String
        var text: String
    }

    func answer(_ messages: [Message], grammar: String, temperature: Float, model: URL) throws -> String {
        if loaded != model { unload() } // another one has been chosen
        if llama == nil { (llama, loaded) = (pos_llama_open(model.path(percentEncoded: false), Self.context), model) }
        guard let llama else { throw CoreError(message: "Qwen cannot be loaded") }
        let roles = messages.map { strdup($0.role) }, texts = messages.map { strdup($0.text) }
        defer { (roles + texts).forEach { free($0) } }
        let answer = pos_llama_chat(llama, roles.map { UnsafePointer($0) }, texts.map { UnsafePointer($0) }, Int32(messages.count),
                                    grammar, temperature, Self.longestAnswer)
        guard let answer else { throw CoreError(message: "Qwen did not answer") }
        defer { free(answer) }
        return String(cString: answer)
    }

    func unload() {
        pos_llama_close(llama)
        (llama, loaded) = (nil, nil)
    }
}

/// One conversation with it.
final class QwenModel: CardModel {
    private let file: URL
    private let grammar: String
    private var messages: [Qwen.Message]

    init(file: URL, question: Question) {
        self.file = file
        grammar = question.grammar
        messages = [.init(role: "system", text: question.system)]
    }

    func card(_ message: String) async throws -> String { try await answer(message, temperature: 0.2) }
    func reminder(_ message: String) async throws -> String { try await answer(message, temperature: 0) }

    private func answer(_ message: String, temperature: Float) async throws -> String {
        messages.append(.init(role: "user", text: message))
        let answer = try await Qwen.shared.answer(messages, grammar: grammar, temperature: temperature, model: file)
        messages.append(.init(role: "assistant", text: answer))
        return answer
    }
}

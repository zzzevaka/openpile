import Foundation

struct Tag: Codable, Hashable, Identifiable {
    var id: String
    var name: String
}

/// Said about a note: by the user, or by an agent through the command line, when a note is a task.
struct Comment: Hashable, Identifiable {
    var id: String
    var createdAt: Date
    /// Nil: the user.
    var author: String?
    var text: String
}

/// Something that belongs to a note beside its text.
struct Attachment: Hashable, Identifiable {
    var id: String
    var kind: AttachmentKind
    /// The name of the file; the original text has none.
    var path: String?
    /// Read in the picture, heard in the recording, or the original text itself. Nil: not yet.
    var text: String?
    /// What was heard is part of the note's own text already: it was dictated into it.
    var inText = false
}

enum Place: Hashable {
    /// What is to be dealt with.
    case stack
    /// One of the user's own, by its id.
    case folder(String)
    /// Done with. It does not remind.
    case archive

    /// As it is stored.
    init(key: String) { self = key == "stack" ? .stack : key == "archive" ? .archive : .folder(key) }

    var key: String {
        switch self {
        case .stack: "stack"
        case .folder(let id): id
        case .archive: "archive"
        }
    }
}

struct Folder: Hashable, Identifiable {
    var id: String
    var name: String
    /// Opens only after Face ID, Touch ID or the password; the command line never shows it.
    var locked = false

    var place: Place { .folder(id) }
}

/// Where a title or a text comes from. An edit by the user always wins.
enum Source { case user, model, ownWords }

enum JobStatus: String { case pending, running, completed, failed }

/// A note as it is shown.
struct Item: Hashable, Identifiable {
    var id: String
    var createdAt: Date
    var title: String
    var titleSource: Source
    /// The user's edit, the model's version, or the user's own words as they came. If one of the
    /// first two differs from these words, they are an attachment.
    var text: String
    var textSource: Source
    /// The text, or empty if it only says what the title says.
    var preview: String
    var attachments: [Attachment]
    var place: Place
    var tags: [Tag]
    /// By the model, without those that the note has.
    var suggestedTags: [String]
    var jobStatus: JobStatus
    var jobError: String?
    var reminder: Reminder?
    /// The oldest first.
    var comments: [Comment] = []

    var isProcessing: Bool { jobStatus == .pending || jobStatus == .running }
}

/// A note whose card is to be made.
struct Job {
    /// Changes when the card is started anew.
    var id: String
    var item: String
    /// Runs before this one.
    var attempts: Int
    /// What the user wrote.
    var text: String?
    var attachments: [Attachment]

    static let longest = 3
    var canRetry: Bool { attempts + 1 < Self.longest }

    var ownWords: String { Words.own(text, attachments) }

    /// What was read in the pictures, if it is enough to say something about them. The model
    /// does not see the pictures: asked about one with a word or two, it makes up the rest.
    var pictureText: String {
        let text = attachments.filter { $0.kind == .image }.compactMap(\.text).filter { !$0.isEmpty }.joined(separator: "\n\n")
        return text.count(where: \.isWordPart) < 12 ? "" : text
    }
}

/// What the model made of a note.
struct Card: Equatable, Decodable {
    var title = ""
    var description = ""
    var tags: [String] = []

    /// Without what is too long, empty or there twice.
    var normalized: Card {
        var seen: Set<String> = []
        let tags = tags.filter { TagName.key($0).map { seen.insert($0).inserted } ?? false }.map(TagName.clean).prefix(4)
        let description = description.trimmingCharacters(in: .whitespacesAndNewlines)
        return Card(title: Words.capitalized(String(title.trimmingCharacters(in: .whitespacesAndNewlines).prefix(120))),
                    description: String(description.prefix(1000)), tags: Array(tags))
    }
}

/// An error with a code that has a translation, or with a text of its own.
struct CoreError: LocalizedError, Equatable {
    var message: String

    static let notFound = CoreError(message: "not_found")
    static let passed = CoreError(message: "reminder_past")
    static let badTime = CoreError(message: "reminder_invalid")
    static let emptyNote = CoreError(message: "empty_note")
    static let badTag = CoreError(message: "tag_invalid")
    static let badFolder = CoreError(message: "folder_invalid")
    static let emptyComment = CoreError(message: "empty_comment")

    var errorDescription: String? {
        switch self {
        case .notFound: String(localized: "This note is gone.")
        case .passed: String(localized: "This time has already passed.")
        case .badTime: String(localized: "This time cannot be used.")
        case .emptyNote: String(localized: "The note is empty.")
        case .badTag: String(localized: "A tag has 1 to 40 characters.")
        case .badFolder: String(localized: "A folder needs a name of its own, with 1 to 40 characters.")
        case .emptyComment: String(localized: "The comment is empty.")
        default: message
        }
    }
}

extension Character {
    var isWordPart: Bool { isLetter || isNumber }
}

enum Words {
    /// The user's own: what was written, and what was said in recordings.
    static func own(_ text: String?, _ attachments: [Attachment]) -> String {
        let said = attachments.filter { $0.kind == .audio && !$0.inText }.compactMap(\.text)
        return ([text ?? ""] + said).map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: "\n\n")
    }

    static func split(_ text: String) -> [String] { text.lowercased().split { !$0.isWordPart }.map(String.init) }

    /// Equal apart from case, punctuation and spacing.
    static func same(_ a: String, _ b: String) -> Bool { !a.allSatisfy(\.isWhitespace) && split(a) == split(b) }

    /// The title without a model: the start of the words.
    static func title(_ words: String) -> String { String(words.split(whereSeparator: \.isWhitespace).joined(separator: " ").prefix(60)) }

    /// With a capital, unless the first word has some of its own ("iPhone").
    static func capitalized(_ text: String) -> String {
        guard let word = text.split(whereSeparator: \.isWhitespace).first, word.allSatisfy(\.isLowercase) else { return text }
        return text.prefix(1).uppercased() + text.dropFirst()
    }
}

enum TagName {
    /// As it is shown: without spaces around it and the # before it.
    static func clean(_ name: String) -> String {
        let name = name.precomposedStringWithCanonicalMapping.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return name.drop { $0 == "#" }.trimmingCharacters(in: .whitespaces)
    }

    /// The same for all ways to write a tag. Nil if it is none.
    static func key(_ name: String) -> String? {
        let name = clean(name)
        guard 1...40 ~= name.count else { return nil }
        return name.folding(options: .caseInsensitive, locale: nil).precomposedStringWithCanonicalMapping
    }

    /// The tags in use that a word of begins with what is typed, in their order; not those the note has, nor the one typed.
    static func completions(of typed: String, among names: [String], besides assigned: [String], limit: Int = 5) -> [String] {
        guard let typed = key(typed) else { return [] }
        let skipped = Set(assigned.compactMap(key) + [typed])
        return Array(names.filter { name in
            guard let name = key(name), !skipped.contains(name) else { return false }
            return name.hasPrefix(typed) || name.contains(" " + typed) || name.contains("-" + typed)
        }.prefix(limit))
    }
}

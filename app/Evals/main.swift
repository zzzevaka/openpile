// Cards and reminders of Apple's model. Run by scripts/evals.sh on a Mac with Apple Intelligence.
import Foundation

let notes = [
    "buy milk",
    "Remind me every half an hour to clean my room.",
    "Remind me tomorrow to book a dentist",
    "Remind me to email Tom",
    "Dentist on Wednesday at 4 pm, remind me two hours before",
    "Check the oven, remind me in an hour and a half",
    "Remind me on 25 December at 10 to call grandma",
    "Remind me every Thursday at 7 pm to take out the trash",
    "Remind me every day to stretch",
    "He reminded me of that evening in Lisbon",
    "Check why the deploy failed on staging yesterday, logs are in Grafana",
    "Call Мария about the contract",
    "idea: export notes to the calendar",
    "Send the report to Ana by Friday, she asked to add the numbers for November",
    "The meeting with Igor went well. He sends the contract on Tuesday, and we pay the first invoice by the end of the month. Warn accounting.",
    "Llamar a Carlos",
    "Comprar pan y leche",
    "Recuérdame mañana a las ocho sacar la basura",
    "Enviar el informe a Ana antes del viernes, pidió añadir las cifras de noviembre",
    "купить молоко",
]

/// The reminder that the note asks for, as the app would set it.
func reminder(_ note: String, said: Date) async throws -> (answer: String, reminder: (LocalTime, Repeat?)?) {
    guard let question = Prompts.reminder(note) else { return ("", nil) }
    let answer = try await AppleModel(instructions: question.system).reminder(question.user)
    return (answer, Spoken(try Prompts.parse(answer, as: Spoken.Answer.self), in: note).resolve(said: said, in: .current))
}

func text(_ repeating: Repeat?) -> String { repeating.map { " \($0.every) \($0.unit)" } ?? "" }

let arguments = CommandLine.arguments.dropFirst()
if arguments.first == "--count" {
    // A file with the expected reminder and the note in each line, said on Saturday, 12 December 2026, at 21:40.
    let said = LocalTime("2026-12-12T21:40")!.moment(in: .current)
    var right = 0, all = 0
    for line in try String(contentsOfFile: arguments.last!, encoding: .utf8).split(separator: "\n") {
        let parts = line.split(separator: "\t", maxSplits: 1).map(String.init)
        guard parts.count == 2, NoteLanguage.isKnown(parts[1]) else { continue }
        let note = parts[1].replacing("\\n", with: "\n")
        let (answer, found) = (try? await reminder(note, said: said)) ?? ("no answer", nil)
        let next = found.flatMap { Reminder($0.0.text, $0.1, now: said)?.nextAt }.map { String(LocalTime($0, in: .current).text.prefix(16)) }
        let got = next.map { $0 + text(found?.1) } ?? "none"
        all += 1
        if got == parts[0] { right += 1 } else { print("WRONG \(note)\n   want \(parts[0])\n   got  \(got)\n   \(answer)") }
    }
    print("\(right) of \(all) right")
    exit(0)
}
print("model ready: \(AppleModel.isReady)")
for note in arguments.isEmpty ? notes : Array(arguments) {
    print("\n\(note)")
    guard NoteLanguage.isKnown(note) else { print("   kept as it is"); continue }
    let started = Date.now
    let job = Job(id: "", item: "", attempts: 0, text: note, attachments: [])
    do {
        let question = Prompts.card(for: job, tags: [])
        let model = AppleModel(instructions: question.system)
        var message = question.user
        for retried in [false, true] {
            switch try Prompts.check(try await model.card(message), for: job, retried: retried) {
            case .keep(let card):
                print("   \(card.title) | \(card.description) | \(card.tags.joined(separator: ", "))\(retried ? " (asked again)" : "")")
            case .askAgain(let again):
                message = again
                continue
            }
            break
        }
    } catch { print("   no card, final \(AppleModel.isFinal(error)): \(error)") }
    do {
        let (answer, found) = try await reminder(note, said: .now)
        if !answer.isEmpty { print("   \(answer)\n   reminder: \(found.map { $0.0.text + text($0.1) } ?? "none")") }
    } catch { print("   no reminder: \(error)") }
    print(String(format: "   %.1f s", -started.timeIntervalSinceNow))
}

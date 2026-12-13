// Cards and reminders of the app's models for a person to judge, like `cargo run --example
// cards|reminders` for the Mac's. Run by scripts/ios-evals.sh on a Mac with Apple Intelligence.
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
    "Напомни мне позвонить барберу",
    "Отправить отчёт Ане до пятницы, она просила добавить цифры за ноябрь",
    "проверить CDC миграцию",
    "Задеплоить новый build на staging и проверить логи в Grafana",
    "Разобраться, почему в Kubernetes падает pod с ошибкой OOMKilled",
    "Встреча с Игорем прошла хорошо. Договорились, что он пришлёт договор во вторник, а мы до конца месяца оплатим первый счёт. Надо предупредить бухгалтерию.",
    "Напоминаем мне каждые полчаса убрать в комнате.",
    "Купить билеты в Мадрид, напомни через два дня",
]

struct Checked: Decodable {
    var card: Card?
    var again: String?
}

let core = try Core(database: URL.temporaryDirectory.appending(path: "\(UUID().uuidString).sqlite"))
/// Qwen as the Mac app has it, or the file in $QWEN.
func model(for question: Question) -> any CardModel {
    if question.model == .apple { return AppleModel(instructions: question.system) }
    let mac = URL.applicationSupportDirectory.appending(path: "app.putonstack.dev/models/hf/Qwen/Qwen3-VL-4B-Instruct-GGUF/Qwen3VL-4B-Instruct-Q4_K_M.gguf")
    return QwenModel(file: ProcessInfo.processInfo.environment["QWEN"].map { URL(filePath: $0) } ?? mac, question: question)
}

if CommandLine.arguments.dropFirst().first == "--answers" {
    // For crates/mobile/examples/reminders.rs: an answer per line.
    for note in CommandLine.arguments.dropFirst(2) {
        let question = try core.ask("ask_reminder", ["text": note], as: Question.self)
        let answer: String? = if let question { try? await model(for: question).reminder(question.user) } else { nil }
        print((answer ?? "").replacingOccurrences(of: "\n", with: " "))
    }
    await Qwen.shared.unload()
    exit(0)
}
print("model ready: \(AppleModel.isReady)")
for note in CommandLine.arguments.count > 1 ? Array(CommandLine.arguments.dropFirst()) : notes {
    print("\n\(note)")
    try core.run("create", ["kind": CaptureKind.text, "text": note])
    guard let job = try core.ask("claim", as: Claimed.self)?.job,
          let question = try core.ask("ask_card", ["job": job, "fallback_lang": "English", "language": AppleModel.language(of: note)], as: Question.self) else { continue }
    let started = Date.now
    do {
        let model = model(for: question)
        var answer = try await model.card(question.user)
        for retried in [false, true] {
            let checked = try core.ask("check_card", ["job": job, "answer": answer, "retried": retried], as: Checked.self)
            if let card = checked?.card {
                print("   \(card.title) | \(card.description) | \(card.tags.joined(separator: ", "))\(retried ? " (asked again)" : "")")
                break
            }
            answer = try await model.card(checked?.again ?? "")
        }
    } catch { print("   no card, final \(AppleModel.isFinal(error)): \(error)") }
    do {
        if let question = try core.ask("ask_reminder", ["text": note], as: Question.self) {
            let answer = try await model(for: question).reminder(question.user)
            try core.run("check_reminder", ["id": job.itemId, "text": note, "answer": answer])
            let set = try core.ask("get", ["id": job.itemId], as: Item.self)?.reminder
            print("   \(answer)\n   reminder: \(set.map { "\($0.start) \($0.repeat.map { "every \($0.every) \($0.unit)" } ?? "once")" } ?? "none")")
        }
    } catch { print("   no reminder: \(error)") }
    print(String(format: "   %.1f s", -started.timeIntervalSinceNow))
}

await Qwen.shared.unload() // ggml wants to be closed before the program ends

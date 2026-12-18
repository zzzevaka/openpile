import Foundation
import Testing
@testable import OpenPile

struct PromptTests {
    func job(_ text: String?, seen: String? = nil) -> Job {
        Job(id: "j", item: "i", attempts: 0, text: text, attachments: seen.map { [Attachment(id: "a", kind: .image, path: "a.png", text: $0)] } ?? [])
    }

    func answer(_ title: String, _ description: String = "", tags: [String] = []) throws -> String {
        "```json\n\(String(decoding: try JSONSerialization.data(withJSONObject: ["title": title, "description": description, "tags": tags]), as: UTF8.self))\n```"
    }

    @Test func onlyWordsAboutRemindingCostARequest() {
        for yes in ["Напомни завтра", "поставь напоминание", "Remind me", "recuérdame", "напоминай мне", "Напоминаем мне каждые полчаса"] {
            #expect(Prompts.reminder(yes) != nil, "\(yes)")
        }
        for no in ["купить молоко завтра в 9", "Напоминаем об отключении воды", "Напоминаем, что офис закрыт"] { #expect(Prompts.reminder(no) == nil, "\(no)") }
    }

    @Test func theQuestionHasTheWordsTheTagsAndTheLanguage() {
        let question = Prompts.card(for: job("Remind me tomorrow to buy milk and bread"), tags: ["work", "дом"])
        #expect(question.system.contains("Existing tags: work, дом") && question.system.contains("The note is in English"))
        #expect(question.user.contains("buy milk") && question.user.contains("stored separately") && !question.user.contains("screenshot"))
        #expect(Prompts.card(for: job("x"), tags: []).system.contains("(none yet)"))
    }

    @Test func aPictureWithoutTextIsNotTalkedAbout() {
        for seen in ["", "No not"] {
            #expect(job("What is on the screen?", seen: seen).pictureText.isEmpty)
            #expect(!Prompts.card(for: job("What is on the screen?", seen: seen), tags: []).user.contains("screenshot"))
        }
        let question = Prompts.card(for: job("pay by Friday", seen: "Invoice 4471, total 148 EUR"), tags: [])
        #expect(question.user.contains("pay by Friday") && question.user.contains("Invoice 4471"))
    }

    @Test func aTranslationIsAskedForAgainAndThenDropped() throws {
        let note = job("купить молоко")
        #expect(try Prompts.check(answer("купить молоко", tags: ["дом"]), for: note, retried: false) == .keep(Card(title: "Купить молоко", tags: ["дом"])))
        guard case .askAgain = try Prompts.check(answer("Buy milk"), for: note, retried: false) else { return #expect(Bool(false)) }
        #expect(try Prompts.check(answer("Buy milk", tags: ["shopping", "дом"]), for: note, retried: true) == .keep(Card(tags: ["дом"])))
        let picture = job(nil, seen: "Ваш заказ 4471 готов к выдаче в пункте на улице Ленина")
        guard case .askAgain = try Prompts.check(answer("Order 4471 is ready"), for: picture, retried: false) else { return #expect(Bool(false)) }
        #expect(try Prompts.check(answer("Order 4471 is ready"), for: picture, retried: true) == .keep(Card(title: "Order 4471 is ready")))
        #expect(throws: (any Error).self) { try Prompts.check("I cannot", for: note, retried: false) }
    }

    @Test func aCardAboutSomethingElseIsDropped() throws {
        // Seen on an iPhone: the model copied an example of its instructions.
        #expect(try Prompts.check(answer("Call the barber", "name: john", tags: ["work"]), for: job("Hey pal"), retried: false) == .keep(Card()))
        #expect(try Prompts.check(answer("Hey pal", "name: john"), for: job("Hey pal"), retried: false) == .keep(Card(title: "Hey pal")))
        #expect(try Prompts.check(answer("Calling Mom about contracts", tags: ["family"]), for: job("call mom about the contract"), retried: false)
            == .keep(Card(title: "Calling Mom about contracts", tags: ["family"])))
        #expect(try Prompts.check(answer("Покупка молока"), for: job("купить молоко и хлеб"), retried: false) == .keep(Card(title: "Покупка молока")))
        #expect(try Prompts.check(answer("Pay invoice 4471"), for: job("pay by Friday", seen: "Invoice 4471, total 148 EUR"), retried: false)
            == .keep(Card(title: "Pay invoice 4471")))
        #expect(Prompts.grounded("", in: "x") && Prompts.grounded("OK", in: "fine") && !Prompts.grounded("Call the barber", in: "Hey pal"))
    }

    @Test func cardsAreTidy() throws {
        let long = Card(title: String(repeating: "t", count: 500), description: String(repeating: "d", count: 5000), tags: (0..<10).map { "tag\($0)" }).normalized
        #expect(long.title.count == 120 && long.description.count == 1000 && long.tags.count == 4)
        #expect(Card(title: " x ", tags: ["Rust", "#rust", "", "Дизайн"]).normalized == Card(title: "X", tags: ["Rust", "Дизайн"]))
        #expect(try Prompts.check(answer("Buy milk", "Buy  milk."), for: job("buy milk"), retried: false) == .keep(Card(title: "Buy milk")), "repeats the note")
        #expect(Words.capitalized("iPhone не заряжается") == "iPhone не заряжается" && Words.capitalized("2 билета") == "2 билета")
        #expect(Words.same("Позвонить маме.", "позвонить  маме") && !Words.same("Позвонить маме, код 12", "позвонить маме") && !Words.same("", ""))
        #expect(Words.title("  a\n b ") == "a b")
    }

    @Test func scriptsTellATranslation() {
        #expect(!NoteLanguage.sameScript("купить молоко", "Buy milk") && NoteLanguage.sameScript("проверить CDC миграцию", "Проверить миграцию CDC"))
        #expect(NoteLanguage.sameScript("Deploy build на staging", "Deploy build"), "mixed itself")
        #expect(NoteLanguage.sameScript("4471", "Code 4471"))
        #expect(NoteLanguage.isStray("家务", in: "убрать в комнате") && !NoteLanguage.isStray("grafana", in: "логи в Grafana"))
    }
}

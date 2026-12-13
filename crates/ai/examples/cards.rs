//! Does the model keep to what a note says, and to its language?
//! cargo run -p putonstack-ai --example cards -- <data_dir> [model file]
//! (a directory of its own with `models` linked into it, as for the `reminders` example)
//! Prints every card. Marks a wrong language, and words of the description that are not in
//! the note, for a person to judge.
use putonstack_ai::{Ai, ServerKind};

const NOTES: &[(&str, &str)] = &[
    ("ru", "Напомни мне позвонить барберу"),
    ("ru", "купить молоко"),
    ("ru", "позвонить маме"),
    ("ru", "Записать Машу к врачу"),
    ("ru", "Отправить отчёт Ане до пятницы, она просила добавить цифры за ноябрь"),
    ("ru", "идея: экспорт заметок в календарь"),
    ("ru", "Посмотреть фильм Дюна 2"),
    ("ru", "Забрать посылку на почте, код 4471"),
    ("ru", "проверить CDC миграцию"),
    ("ru", "Задеплоить новый build на staging и проверить логи в Grafana"),
    ("ru", "Разобраться, почему в Kubernetes падает pod с ошибкой OOMKilled"),
    ("ru", "Встреча с Игорем прошла хорошо. Договорились, что он пришлёт договор во вторник, а мы до конца месяца оплатим первый счёт. Надо предупредить бухгалтерию."),
    ("en", "Remind me every half an hour to clean up my room."),
    ("en", "Remind me every half an hour to clean my room."),
    ("en", "Remind me tomorrow to book a dentist"),
    ("ru", "Напоминаем мне каждые полчаса убрать в комнате."),
    ("ru", "Напомни завтра в 9 утра отправить отчёт Ане"),
    ("ru", "Купить билеты в Мадрид, напомни через два дня"),
    ("es", "Recuérdame mañana a las ocho sacar la basura"),
    ("en", "Dentist on Wednesday at 4 pm, remind me two hours before"),
    ("en", "Remind me to email Tom"),
    ("en", "buy milk"),
    ("en", "Check why the deploy failed on staging yesterday, logs are in Grafana"),
    ("en", "Call Мария about the contract"),
    ("es", "Llamar a Carlos"),
    ("es", "Comprar pan y leche"),
    ("es", "Enviar el informe a Ana antes del viernes, pidió añadir las cifras de noviembre"),
    ("es", "Revisar el pull request de Marta"),
];

fn stem(w: &str) -> String {
    w.to_lowercase().chars().filter(|c| c.is_alphanumeric()).take(5).collect()
}

/// Rough: Cyrillic or not, and for Latin text whether English words got into Spanish.
fn right_language(lang: &str, text: &str) -> bool {
    let cyrillic = text.chars().filter(|c| ('а'..='ё').contains(&c.to_ascii_lowercase()) || ('А'..='Я').contains(c)).count();
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    let has = |words: &[&str]| text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
    match lang {
        "ru" => cyrillic > 0 && cyrillic * 3 > latin,
        "es" => !has(&["the", "call", "buy", "send", "report", "review", "to", "and", "milk", "bread", "before", "friday"]),
        _ => latin > cyrillic && !has(&["llamar", "comprar", "enviar", "el", "la"]),
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ai = Ai::new(std::path::Path::new(&args[1]));
    if let Some(file) = args.get(2) {
        ai.set_model(ServerKind::Llama, file).expect("model file relative to models/");
    }
    let (mut wrong, mut leaking) = (0, 0);
    for (lang, note) in NOTES {
        let card = ai.card_from_text(note, &["work".into(), "health".into()], "a text note").await.unwrap();
        let known: Vec<String> = note.split_whitespace().map(stem).collect();
        let new: Vec<&str> = (card.description.split_whitespace())
            .filter(|w| stem(w).chars().count() >= 4 && !known.contains(&stem(w)))
            .collect();
        let ok = right_language(lang, &card.title) && (card.description.is_empty() || right_language(lang, &card.description));
        wrong += usize::from(!ok);
        // When to remind is in the reminder, not in the title.
        const TIMES: &[&str] = &["remind", "напом", "recuerd", "recuérd", "recordat", "every", "minute", "half", "tomorrow", "полчаса", "завтра", "через", "mañana", "hours before"];
        let title = card.title.to_lowercase();
        let leaks = note.to_lowercase().split(' ').any(|w| ["remind", "напом", "recuérd"].iter().any(|s| w.starts_with(s)))
            && TIMES.iter().any(|w| title.contains(w));
        leaking += usize::from(leaks);
        if leaks {
            println!("LEAK");
        }
        println!("{} {note}\n   title: {}\n   description: {:?} tags: {:?}", if ok { "ok   " } else { "WRONG" }, card.title, card.description, card.tags);
        if !new.is_empty() {
            println!("   new words: {new:?}");
        }
    }
    println!("{leaking} titles with the time of the reminder");
    println!("{} of {} in the right language", NOTES.len() - wrong, NOTES.len());
    ai.shutdown().await;
}

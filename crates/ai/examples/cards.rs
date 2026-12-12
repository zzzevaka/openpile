//! Does the model keep to what a note says? cargo run -p putonstack-ai --example cards -- <data_dir>
//! (a directory of its own with `models` linked into it, as for the `reminders` example)
//! Prints every card; a word of the description that is not in the note is marked, for a person to judge.
use putonstack_ai::Ai;

const NOTES: &[&str] = &[
    "Напомни мне позвонить барберу",
    "купить молоко",
    "позвонить маме",
    "Remind me to email Tom",
    "Записать Машу к врачу",
    "Отправить отчёт Ане до пятницы, она просила добавить цифры за ноябрь",
    "идея: экспорт заметок в календарь",
    "Посмотреть фильм Дюна 2",
    "Check why the deploy failed on staging yesterday, logs are in Grafana",
    "Llamar a Carlos",
    "Забрать посылку на почте, код 4471",
];

fn stem(w: &str) -> String {
    w.to_lowercase().chars().filter(|c| c.is_alphanumeric()).take(5).collect()
}

#[tokio::main]
async fn main() {
    let ai = Ai::new(std::path::Path::new(&std::env::args().nth(1).expect("data dir")));
    for note in NOTES {
        let card = ai.card_from_text(note, &[], "a text note", "English").await.unwrap();
        let known: Vec<String> = note.split_whitespace().map(stem).collect();
        let new: Vec<&str> = (card.description.split_whitespace())
            .filter(|w| stem(w).chars().count() >= 4 && !known.contains(&stem(w)))
            .collect();
        println!("{note}\n   title: {}\n   description: {:?}\n   new words: {new:?}", card.title, card.description);
    }
    ai.shutdown().await;
}

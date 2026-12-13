//! How well the real model understands spoken reminders:
//! cargo run -p putonstack-ai --example reminders -- <data_dir> [model file]
//! (a directory of its own with `models` linked into it: the one of a running app would stop its servers)
use putonstack_ai::Ai;
use putonstack_core::reminder::{Reminder, Repeat};

/// Expected time and repeat, a tab, the note. Recorded on Saturday, 12 December 2026, 21:40 local time.
const CASES: &str = include_str!("../../prompts/evals/reminders.tsv");

fn local_minute(ms: i64) -> String {
    putonstack_core::local_time(ms).replace(' ', "T")
}

#[tokio::main]
async fn main() {
    let ai = Ai::new(std::path::Path::new(&std::env::args().nth(1).expect("data dir")));
    if let Some(file) = std::env::args().nth(2) {
        ai.set_model(putonstack_ai::ServerKind::Llama, &file).expect("model file relative to models/");
    }
    let recorded = putonstack_core::reminder::local_ms("2026-12-12T21:40").unwrap();
    let mut wrong = 0;
    let total = std::time::Instant::now();
    let cases: Vec<(&str, String)> = CASES.lines().filter_map(|l| l.split_once('\t')).map(|(want, text)| (want, text.replace("\\n", "\n"))).collect();
    for (want, text) in &cases {
        let t = std::time::Instant::now();
        let spoken = ai.spoken_reminder(text).await.unwrap();
        // The first time it comes, as the card shows it.
        let got = spoken.as_ref().and_then(|s| s.resolve(recorded)).and_then(|(start, repeat)| {
            let next = Reminder::new(&start, repeat, recorded)?.next_at?;
            let repeat = repeat.map(|Repeat { every, unit }| format!(" {every} {}", unit.as_str())).unwrap_or_default();
            Some(format!("{}{repeat}", local_minute(next)))
        });
        let got = got.unwrap_or_else(|| "none".into());
        if got != *want {
            wrong += 1;
            println!("WRONG {text}\n   want {want}\n   got  {got}\n   {spoken:?}");
        } else {
            println!("ok    {:.1}s {text:?}", t.elapsed().as_secs_f32());
        }
    }
    println!("{:.1}s on average", total.elapsed().as_secs_f32() / cases.len() as f32);
    println!("{} of {} right", cases.len() - wrong, cases.len());
    ai.shutdown().await;
}

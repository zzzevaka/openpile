//! How well the models of the iPhone app understand spoken reminders: Apple's, and Qwen for Russian.
//! Run by `scripts/ios-evals.sh reminders`, which builds the program that asks the model.
use std::process::Command;

use putonstack_core::reminder::{local_ms, Reminder, Repeat};
use putonstack_core::spoken::{NamedSpoken, Spoken};

const CASES: &str = include_str!("../../prompts/evals/reminders.tsv");

fn main() {
    let ask = std::env::args().nth(1).expect("the program that asks the model");
    let recorded = local_ms("2026-12-12T21:40").unwrap();
    let cases: Vec<(&str, String)> = CASES
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(want, text)| (want, text.replace("\\n", "\n")))
        .collect();
    let out = Command::new(ask).arg("--answers").args(cases.iter().map(|(_, text)| text)).output().unwrap();
    let answers = String::from_utf8(out.stdout).unwrap();
    let (mut right, mut russian) = ([0, 0], 0);
    for ((want, text), answer) in cases.iter().zip(answers.lines()) {
        // An empty line: the note does not mention a reminder, or the model refused.
        let cyrillic = putonstack_prompts::language::is_cyrillic(text);
        russian += usize::from(cyrillic);
        let spoken = match cyrillic {
            true => serde_json::from_str::<Spoken>(answer).ok().map(|a| a.checked(text)),
            false => serde_json::from_str::<NamedSpoken>(answer).ok().map(|a| a.checked(text)),
        };
        let got = spoken.as_ref().and_then(|s| s.resolve(recorded)).and_then(|(start, repeat)| {
            let next = Reminder::new(&start, repeat, recorded)?.next_at?;
            let repeat = repeat.map(|Repeat { every, unit }| format!(" {every} {}", unit.as_str())).unwrap_or_default();
            Some(format!("{}{repeat}", putonstack_core::local_time(next).replace(' ', "T")))
        });
        let got = got.unwrap_or_else(|| "none".into());
        if got == *want {
            right[usize::from(cyrillic)] += 1;
        } else {
            println!("WRONG {text}\n   want {want}\n   got  {got}\n   {answer}");
        }
    }
    println!("Apple: {} of {} right", right[0], cases.len() - russian);
    println!("Qwen, in Russian: {} of {russian} right", right[1]);
}

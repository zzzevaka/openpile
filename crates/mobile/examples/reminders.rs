//! How well a model of the iPhone app understands spoken reminders; Apple's is asked only in the
//! languages it knows. Run by `scripts/ios-evals.sh reminders`, which builds the program that asks the model.
use std::process::Command;

use putonstack_core::reminder::{local_ms, Reminder, Repeat};
use putonstack_core::spoken::{NamedSpoken, Spoken};

const CASES: &str = include_str!("../../prompts/evals/reminders.tsv");
/// Not to be looked at while the prompts or the repairs in core are changed: they show whether a change helps in general.
const HELD_OUT: &str = include_str!("../../prompts/evals/reminders-held-out.tsv");

fn main() {
    let ask = std::env::args().nth(1).expect("the program that asks the model");
    let apple = std::env::var_os("QWEN").is_none();
    let recorded = local_ms("2026-12-12T21:40").unwrap();
    let held_out = std::env::args().nth(2).is_some();
    let cases: Vec<(&str, String)> = if held_out { HELD_OUT } else { CASES }
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(want, text)| (want, text.replace("\\n", "\n")))
        .filter(|(_, text)| !apple || !putonstack_prompts::language::is_cyrillic(text))
        .collect();
    let out = Command::new(ask).arg("--answers").args(cases.iter().map(|(_, text)| text)).output().unwrap();
    let answers = String::from_utf8(out.stdout).unwrap();
    let mut right = 0;
    for ((want, text), answer) in cases.iter().zip(answers.lines()) {
        // An empty line: the note does not mention a reminder, or the model refused.
        let spoken = match apple {
            false => serde_json::from_str::<Spoken>(answer).ok().map(|a| a.checked(text)),
            true => serde_json::from_str::<NamedSpoken>(answer).ok().map(|a| a.checked(text)),
        };
        let got = spoken.as_ref().and_then(|s| s.resolve(recorded)).and_then(|(start, repeat)| {
            let next = Reminder::new(&start, repeat, recorded)?.next_at?;
            let repeat = repeat.map(|Repeat { every, unit }| format!(" {every} {}", unit.as_str())).unwrap_or_default();
            Some(format!("{}{repeat}", putonstack_core::local_time(next).replace(' ', "T")))
        });
        let got = got.unwrap_or_else(|| "none".into());
        if got == *want {
            right += 1;
        } else {
            println!("WRONG {text}\n   want {want}\n   got  {got}\n   {answer}");
        }
    }
    println!("{right} of {} right", cases.len());
}

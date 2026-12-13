//! How well the real model understands spoken reminders:
//! cargo run -p putonstack-ai --example reminders -- <data_dir> [model file]
//! (a directory of its own with `models` linked into it: the one of a running app would stop its servers)
use putonstack_ai::Ai;
use putonstack_core::reminder::{Reminder, Repeat};

/// Recorded on Saturday, 12 December 2026, 21:40 local time.
const CASES: &[(&str, &str)] = &[
    ("Надо купить молоко. Напомни мне об этом через полчаса.", "2026-12-12T22:10"),
    ("Напомни через 15 минут выключить духовку", "2026-12-12T21:55"),
    ("Напомни через час позвонить маме", "2026-12-12T22:40"),
    ("Напомни через полтора часа проверить сборку", "2026-12-12T23:10"),
    ("Напомни мне завтра в девять утра отправить отчёт", "2026-12-13T09:00"),
    ("Отправить отчёт Ане, напомни завтра", "2026-12-13T09:00"),
    ("Напомни завтра вечером забрать посылку", "2026-12-13T19:00"),
    ("Поставь напоминание на понедельник на 10:30, созвон с банком", "2026-12-14T10:30"),
    ("В пятницу в три часа дня напомни про встречу с Игорем", "2026-12-18T15:00"),
    ("Напомни 25 декабря в полдень поздравить Марию", "2026-12-25T12:00"),
    ("Напоминай мне каждый день в 8 утра пить витамины", "2026-12-13T08:00 1 day"),
    ("Каждую пятницу в 18:00 напоминай сдавать отчёт", "2026-12-18T18:00 1 week"),
    ("Напоминай каждые два часа размяться", "2026-12-12T23:40 2 hour"),
    ("Напомни через три дня в десять утра полить цветы", "2026-12-15T10:00"),
    ("Напомни через неделю продлить домен", "2026-12-19T21:40"),
    ("Напомни в десять вечера закрыть окна", "2026-12-12T22:00"),
    ("Аня напомнила мне вчера про день рождения, подарок уже купили", "none"),
    ("Этот фильм напоминает мне старые комедии", "none"),
    ("Напомни мне как-нибудь посмотреть этот фильм", "none"),
    ("Remind me in 30 minutes to check the oven", "2026-12-12T22:10"),
    ("I need to call the bank, remind me tomorrow at 9 am", "2026-12-13T09:00"),
    ("Remind me on Tuesday at 4:15 pm about the dentist", "2026-12-15T16:15"),
    ("Remind me every Monday at 10 to send the invoice", "2026-12-14T10:00 1 week"),
    ("This song reminds me of last summer", "none"),
    ("Recuérdame en dos horas llamar a Carlos", "2026-12-12T23:40"),
    ("Recuérdame mañana a las ocho de la tarde sacar la basura", "2026-12-13T20:00"),
    ("Напомни через минуту проверить чайник", "2026-12-12T21:41"),
    ("Через 45 минут напомни перезвонить Олегу", "2026-12-12T22:25"),
    ("Напомни через два с половиной часа достать пирог", "2026-12-13T00:10"),
    ("Напомни послезавтра в 15:00 забрать документы", "2026-12-14T15:00"),
    ("Напомни в воскресенье позвонить бабушке", "2026-12-13T09:00"),
    ("Каждое утро напоминай мне про зарядку", "2026-12-13T09:00 1 day"),
    ("Напоминай раз в две недели менять фильтр", "2026-12-26T21:40 2 week"),
    ("Так, идея для приложения: добавить экспорт в календарь. Это попросили двое. Напомни мне об этом в понедельник утром, обсудим с командой.", "2026-12-14T09:00"),
    ("Встреча с юристом в четверг в 12, напомни за час", "2026-12-17T11:00"),
    ("В пятницу день рождения у Лены, напомни за день", "2026-12-17T09:00"),
    ("Flight on Wednesday at 6 pm, remind me three hours before", "2026-12-16T15:00"),
    ("Напомни в среду оплатить интернет", "2026-12-16T09:00"),
    ("Remind me in an hour and a half to call Tom", "2026-12-12T23:10"),
    ("Please remind me every day at 7 in the evening to feed the cat", "2026-12-13T19:00 1 day"),
    ("Remind me next Friday to pay the rent", "2026-12-18T09:00"),
    ("купить хлеб, напомнить завтра в 10", "2026-12-13T10:00"),
    ("напомни в 23.30 поставить телефон на зарядку", "2026-12-12T23:30"),
    ("- счёт за свет\n- счёт за интернет\nнапомни 20.12 в 12:00", "2026-12-20T12:00"),
    ("разобраться с этой ошибкой, напомни через 20 мин", "2026-12-12T22:00"),
    ("remind me in 45m", "2026-12-12T22:25"),
    ("remind me tmrw 8am to book flights", "2026-12-13T08:00"),
    ("Hi Leo, just a friendly reminder that our meeting is on Tuesday at 4 pm. Best, Ann", "none"),
    ("Уважаемый клиент! Напоминаем, что 15 декабря в 10:00 будет отключена вода.", "none"),
    ("Make some food remind me every half an hour.", "2026-12-12T22:10 30 minute"),
    ("напоминай каждые 15 минут проверять духовку", "2026-12-12T21:55 15 minute"),
    ("Напоминаем мне каждые полчаса убрать в комнате.", "2026-12-12T22:10 30 minute"),
    ("Remind me every half an hour to clean my room.", "2026-12-12T22:10 30 minute"),
    ("Напомним мне убраться в комнате завтра.\n Напоминаю мне примерно каждый час.", "2026-12-13T09:00 1 hour"),
    ("Напоминай мне завтра каждые два часа пить воду", "2026-12-13T09:00 2 hour"),
    ("Завтра с 10 утра напоминай каждые полчаса разминаться", "2026-12-13T10:00 30 minute"),
    ("Remind me tomorrow every hour to check the server", "2026-12-13T09:00 1 hour"),
    ("Starting Monday at 8 remind me every two days to water the plants", "2026-12-14T08:00 2 day"),
    ("Каждый день болит голова, напомни завтра в 10 записаться к врачу", "2026-12-13T10:00"),
    ("Recuérdame mañana cada dos horas beber agua", "2026-12-13T09:00 2 hour"),
    ("напоминай каждые сорок минут вставать из-за стола", "2026-12-12T22:20 40 minute"),
    ("каждые семь дней напоминай поливать кактус", "2026-12-13T09:00 1 week"),
    ("напоминай ежедневно в 9 вечера про таблетки", "2026-12-13T21:00 1 day"),
    ("remind me every forty-five minutes to stretch", "2026-12-12T22:25 45 minute"),
    ("каждые полчаса напоминай пить воду", "2026-12-12T22:10 30 minute"),
    ("напоминай каждые полтора часа вставать", "2026-12-12T23:10 90 minute"),
    ("Call my mom. Remind me every hour", "2026-12-12T22:40 1 hour"),
    ("напоминай каждый день", "2026-12-13T09:00 1 day"),
    ("remind me every week", "2026-12-13T09:00 1 week"),
    ("Recuérdame cada lunes a las 9 enviar el informe", "2026-12-14T09:00 1 week"),
];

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
    for (text, want) in CASES {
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
    println!("{:.1}s on average", total.elapsed().as_secs_f32() / CASES.len() as f32);
    println!("{} of {} right", CASES.len() - wrong, CASES.len());
    ai.shutdown().await;
}

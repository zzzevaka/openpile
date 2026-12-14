//! Reminders asked for in words, as a model reports them: what it quotes is checked
//! here, and the arithmetic is done here.

use jiff::civil::{Date, DateTime, Time};
use jiff::{tz::TimeZone, Span, Timestamp};
use serde::Deserialize;

use crate::reminder::{Repeat, RepeatUnit, MAX_EVERY};

/// A reminder asked for in words, as the model reports it. The model only repeats
/// what was said; `resolve` does the arithmetic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Spoken {
    /// The words that say when; without them there is no request.
    #[serde(rename = "a")]
    pub time_words: String,
    #[serde(rename = "b")]
    pub repeat_words: String,
    #[serde(rename = "c")]
    pub when: SpokenWhen,
    #[serde(rename = "d")]
    pub amount: i64,
    #[serde(rename = "e")]
    pub unit: String,
    /// "tomorrow", "fri", "12-25" or empty.
    #[serde(rename = "f")]
    pub day: String,
    /// "09:00" or empty.
    #[serde(rename = "g")]
    pub time: String,
    #[serde(rename = "h")]
    pub every: i64,
    /// A `RepeatUnit` or "none".
    #[serde(rename = "i")]
    pub repeat: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpokenWhen {
    #[default]
    None,
    Delay,
    Clock,
    /// `amount` and `unit` before the event at `date` and `time`.
    Before,
}

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// Time of day for "tomorrow" and the like.
const MORNING: Time = Time::constant(9, 0, 0, 0);

impl Spoken {
    /// Repairs what small models get wrong although the words are there: they quote well,
    /// but often misread what they have quoted. `text`: the note.
    pub fn checked(mut self, text: &str) -> Self {
        let note = text.to_lowercase();
        if self.when != SpokenWhen::None && !note.contains(&self.time_words.to_lowercase()) {
            self.time_words = text.into(); // invented, or taken from the examples of the prompt
        }
        let said = self.time_words.to_lowercase();
        self.check_repeat(text);
        let before = ["before", "antes", "за "].iter().any(|w| note.contains(w));
        if self.when == SpokenWhen::Delay && ["before", "antes"].iter().any(|w| said.contains(w)) {
            self.when = SpokenWhen::Before;
        } else if self.when == SpokenWhen::Before && !before {
            self.when = SpokenWhen::Clock;
        }
        if let (SpokenWhen::Delay | SpokenWhen::Before, Some((amount, unit))) = (self.when, length_in(&said)) {
            (self.amount, self.unit) = (amount, unit.as_str().into());
        }
        // "Tomorrow every two hours" reported as a delay of two hours.
        if matches!(self.when, SpokenWhen::Delay | SpokenWhen::Clock) && says_tomorrow(&said) {
            self.when = SpokenWhen::Clock;
            self.day = "tomorrow".into();
        }
        // The day and hour of an event are elsewhere in the note, those of the reminder itself in its words.
        let place = if self.when == SpokenWhen::Before { &note } else { &said };
        if self.when != SpokenWhen::Delay {
            self.day = day_in(place).unwrap_or(self.day);
        }
        if let Some(time) = hour_in(place) {
            self.time = time;
        } else if !names_hour(&note) {
            let part = if self.when == SpokenWhen::Clock { part_of_day(&said) } else { None };
            self.time = part.unwrap_or_default().into();
        }
        if self.when != SpokenWhen::Delay {
            self.time = half_of_day(&said, &self.time).unwrap_or(self.time);
        }
        self
    }

    fn check_repeat(&mut self, text: &str) {
        if !says_again(text) {
            // Small models like to repeat what was asked for once. A reminder too few is the smaller harm.
            self.repeat_words.clear();
            self.repeat.clear();
        }
        if self.when == SpokenWhen::None {
            return;
        }
        if self.repeat_words.trim().is_empty() && RepeatUnit::parse(&self.repeat).is_some() {
            self.repeat_words = "every".into(); // not quoted, but said
        }
        if let Some((every, unit)) = interval(&self.repeat_words) {
            (self.every, self.repeat) = (every, unit.as_str().into());
        } else if !self.repeat_words.trim().is_empty() && RepeatUnit::parse(&self.repeat).is_none() {
            // In words that `interval` does not know. Only a delay tells the interval
            // as well; anything else would be a guess, so it is reminded of once.
            if self.when == SpokenWhen::Delay {
                (self.every, self.repeat) = (self.amount, self.unit.clone());
            }
        }
    }

    /// Start and repeat for `Reminder::new`, counted from the moment of the recording
    /// (UTC ms). None if there is no request or it makes no sense.
    pub fn resolve(&self, recorded_at: i64) -> Option<(String, Option<Repeat>)> {
        self.resolve_in(&crate::zone(), recorded_at)
    }

    fn resolve_in(&self, tz: &TimeZone, recorded_at: i64) -> Option<(String, Option<Repeat>)> {
        // "Every two hours" can be quoted as either.
        if self.time_words.trim().is_empty() && self.repeat_words.trim().is_empty() {
            return None;
        }
        let recorded = Timestamp::from_millisecond(recorded_at).ok()?;
        let now = tz.to_datetime(recorded);
        // "today" says no more than an hour alone; a model writes 00:00 for no hour.
        let time = self.time.parse::<Time>().ok().filter(|t| *t != Time::midnight());
        let start = match self.when {
            SpokenWhen::None => return None,
            SpokenWhen::Delay => self.after_delay(tz, recorded, time)?,
            SpokenWhen::Clock => match self.clock(now, time) {
                Some(at) => at,
                // "Every day" with no hour: at the usual morning hour; "every 3 hours": from now.
                None => match RepeatUnit::parse(&self.repeat).filter(|_| !self.repeat_words.trim().is_empty())? {
                    unit @ (RepeatUnit::Minute | RepeatUnit::Hour) => {
                        let every = self.every.clamp(1, i64::from(MAX_EVERY));
                        let span = if unit == RepeatUnit::Hour { Span::new().hours(every) } else { Span::new().minutes(every) };
                        tz.to_datetime(recorded.checked_add(span).ok()?)
                    }
                    _ => Spoken { time: "09:00".into(), ..self.clone() }.clock(now, Some(MORNING))?,
                },
            },
            SpokenWhen::Before => self.clock(now, time)?.checked_sub(self.span()?).ok()?,
        };
        let repeat = RepeatUnit::parse(&self.repeat)
            .filter(|_| !self.repeat_words.trim().is_empty())
            .map(|unit| match self.every.clamp(1, i64::from(MAX_EVERY)) as u32 {
                // "Every 14 days" is how a model may put "every two weeks".
                days if unit == RepeatUnit::Day && days % 7 == 0 => Repeat { every: days / 7, unit: RepeatUnit::Week },
                every => Repeat { every, unit },
            });
        Some((start.strftime("%Y-%m-%dT%H:%M:%S").to_string(), repeat))
    }

    fn clock(&self, now: DateTime, time: Option<Time>) -> Option<DateTime> {
        match (self.date(now.date()), time) {
            (None, None) => None,
            (Some(date), time) => {
                let at = date.to_datetime(time.unwrap_or(MORNING));
                // "On Saturday at 9", said on Saturday at noon, is a week later.
                let passed = at <= now && WEEKDAYS.contains(&self.day.as_str());
                if passed { at.checked_add(Span::new().weeks(1)).ok() } else { Some(at) }
            }
            // Only a time: the next one on the clock.
            (None, Some(time)) => {
                let today = now.date().to_datetime(time);
                if today > now { Some(today) } else { today.checked_add(Span::new().days(1)).ok() }
            }
        }
    }

    /// The next such day; a weekday that is today means today, like "today" itself.
    fn date(&self, today: Date) -> Option<Date> {
        let after = |days: i64| today.checked_add(Span::new().days(days)).ok();
        match self.day.as_str() {
            "" | "today" => None,
            "tomorrow" => after(1),
            "aftertomorrow" => after(2),
            day => match WEEKDAYS.iter().position(|w| *w == day) {
                Some(weekday) => {
                    let now = i64::from(today.weekday().to_monday_zero_offset());
                    after((weekday as i64 - now).rem_euclid(7))
                }
                None => {
                    // Month and day, also the other way round as people write it ("20-12").
                    let parse = |d: &str| format!("{}-{d}", today.year()).parse::<Date>().ok();
                    let day = day.replace(['.', '/'], "-");
                    let day = day.as_str();
                    let swapped = day.split_once('-').map(|(a, b)| format!("{b}-{a}"));
                    let this_year = parse(day).or_else(|| parse(&swapped?))?;
                    if this_year >= today { Some(this_year) } else { this_year.checked_add(Span::new().years(1)).ok() }
                }
            },
        }
    }

    fn after_delay(&self, tz: &TimeZone, recorded: Timestamp, time: Option<Time>) -> Option<DateTime> {
        let span = self.span()?;
        if matches!(self.unit.as_str(), "minute" | "hour") {
            return Some(tz.to_datetime(recorded.checked_add(span).ok()?)); // real time, also over a clock change
        }
        let day = tz.to_datetime(recorded).checked_add(span).ok()?;
        Some(time.map_or(day, |t| day.date().to_datetime(t)))
    }

    fn span(&self) -> Option<Span> {
        // A longer delay is a misunderstanding, not a plan.
        let n = Some(self.amount).filter(|n| (1..=1000).contains(n))?;
        Some(match self.unit.as_str() {
            "minute" => Span::new().minutes(n),
            "hour" => Span::new().hours(n),
            "day" => Span::new().days(n),
            "week" => Span::new().weeks(n),
            "month" => Span::new().months(n),
            "year" => Span::new().years(n),
            _ => return None,
        })
    }
}

fn tokens(words: &str) -> Vec<String> {
    words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// Whether a note asks for anything more than once.
fn says_again(text: &str) -> bool {
    const AGAIN: [&str; 33] = [
        "кажд", "раз в ", "ежечасн", "ежедневн", "еженедельн", "ежемесячн", "every ", "each ", "hourly", "daily", "weekly", "monthly",
        "ежегодн", "yearly", "annually", "anualmente",
        "cada ", "todos los", "todas las", "diariamente", "semanalmente", "mensualmente", "по утрам", "по вечерам",
        "по понедельникам", "по вторникам", "по средам", "по четвергам", "по пятницам", "по субботам", "по воскресеньям", "по будням",
        "по выходным",
    ];
    let text = text.to_lowercase();
    AGAIN.iter().any(|w| text.contains(w))
}

/// "At 4 pm", "at 16:30", "a las 9" as "16:00", "16:30", "09:00", if the text names one hour only.
fn hour_in(text: &str) -> Option<String> {
    let text = text.to_lowercase().replace("a las ", "at ").replace("a la ", "at ");
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
    let mut hours = words.windows(2).enumerate().filter(|(_, w)| w[0] == "at").filter_map(|(i, w)| {
        let said = w[1].trim_end_matches(['.', '!', '?']);
        let digits = said.trim_end_matches("am").trim_end_matches("pm");
        let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
        let (hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
        let pm = said.ends_with("pm") || words.get(i + 2).is_some_and(|w| w.starts_with("pm") || w.starts_with("p.m"));
        Time::new(if pm && hour < 12 { hour + 12 } else { hour }, minute, 0, 0).ok()
    });
    let hour = hours.next()?;
    hours.next().is_none().then(|| hour.strftime("%H:%M").to_string())
}

/// Whether the note names an hour at all, in digits or words.
fn names_hour(note: &str) -> bool {
    note.contains(|c: char| c.is_ascii_digit()) || note.contains("в час") || tokens(note).iter().any(|w| number(w).is_some())
}

/// The length of time in "через полтора часа", "two hours before" or "напомни через 20 минут".
fn length_in(words: &str) -> Option<(i64, RepeatUnit)> {
    let after = ["через ", "in ", "en ", "dentro de ", "за "].iter().filter_map(|w| {
        let at = words.rfind(w)?;
        let starts_word = at == 0 || words[..at].ends_with(|c: char| !c.is_alphanumeric());
        starts_word.then(|| &words[at + w.len()..])
    });
    std::iter::once(words).chain(after).find_map(|w| interval(&format!("every {w}")))
}

/// The one day that the words name: a weekday, the day after tomorrow, or a day of a month.
fn day_in(words: &str) -> Option<String> {
    const DAYS: [(&str, [&str; 3]); 7] = [
        ("mon", ["monday", "lunes", "понедельник"]),
        ("tue", ["tuesday", "martes", "вторник"]),
        ("wed", ["wednesday", "miércoles", "сред"]),
        ("thu", ["thursday", "jueves", "четверг"]),
        ("fri", ["friday", "viernes", "пятниц"]),
        ("sat", ["saturday", "sábado", "суббот"]),
        ("sun", ["sunday", "domingo", "воскресень"]),
    ];
    const MONTHS: [[&str; 3]; 12] = [
        ["january", "enero", "январ"], ["february", "febrero", "феврал"], ["march", "marzo", "март"], ["april", "abril", "апрел"],
        ["may", "mayo", "мая"], ["june", "junio", "июн"], ["july", "julio", "июл"], ["august", "agosto", "август"],
        ["september", "septiembre", "сентябр"], ["october", "octubre", "октябр"], ["november", "noviembre", "ноябр"], ["december", "diciembre", "декабр"],
    ];
    let said = tokens(words);
    if ["послезавтра", "day after tomorrow", "pasado mañana"].iter().any(|w| words.contains(w)) {
        return Some("aftertomorrow".into());
    }
    for (i, w) in said.iter().enumerate() {
        // A word of its own in English and Spanish ("may", "march"), a stem in Russian.
        let is = |name: &str| if name.is_ascii() { w == name } else { w.starts_with(name) };
        let Some(month) = MONTHS.iter().position(|names| names.iter().any(|n| is(n))) else { continue };
        // "25 December", "25 de diciembre", "December 25".
        let near = [i.wrapping_sub(1), i.wrapping_sub(2), i + 1];
        let day = near.iter().filter_map(|i| said.get(*i)?.trim_end_matches(char::is_alphabetic).parse::<u8>().ok()).find(|d| (1..=31).contains(d));
        if let Some(day) = day {
            return Some(format!("{:02}-{day:02}", month + 1));
        }
    }
    let said: Vec<_> = said.iter().filter(|w| !w.starts_with("средн") && !w.starts_with("средс")).collect(); // not a Wednesday
    let mut named = DAYS.iter().filter(|(_, names)| said.iter().any(|w| names.iter().any(|n| w.starts_with(n))));
    let (day, _) = named.next()?;
    named.next().is_none().then(|| (*day).into())
}

fn part_of_day(words: &str) -> Option<&'static str> {
    const PARTS: [(&str, &str); 12] = [
        ("evening", "19:00"), ("tonight", "19:00"), ("noche", "19:00"), ("вечер", "19:00"),
        ("afternoon", "14:00"), ("tarde", "14:00"), ("noon", "12:00"), ("mediodía", "12:00"), ("полдень", "12:00"),
        ("morning", "09:00"), ("la mañana", "09:00"), ("утр", "09:00"),
    ];
    PARTS.iter().find(|(word, _)| words.contains(word)).map(|(_, time)| *time)
}

fn says_tomorrow(words: &str) -> bool {
    let said = tokens(words);
    said.iter().enumerate().any(|(i, w)| match w.as_str() {
        "завтра" => true,
        "tomorrow" => i == 0 || said[i - 1] != "after",
        // "Por la mañana" is the morning, "pasado mañana" the day after tomorrow.
        "mañana" => i == 0 || !matches!(said[i - 1].as_str(), "la" | "pasado"),
        _ => false,
    })
}

/// A number as a token: digits or a word.
fn number(word: &str) -> Option<i64> {
    const WORDS: [(i64, &[&str]); 18] = [
        (2, &["два", "две", "второй", "вторую", "второе", "two", "other", "second", "dos"]),
        (3, &["три", "третий", "третью", "three", "third", "tres"]),
        (4, &["четыре", "four", "cuatro"]),
        (5, &["пять", "five", "cinco"]),
        (6, &["шесть", "six", "seis"]),
        (7, &["семь", "seven", "siete"]),
        (8, &["восемь", "eight", "ocho"]),
        (9, &["девять", "nine", "nueve"]),
        (10, &["десять", "ten", "diez"]),
        (11, &["одиннадцать", "eleven", "once"]),
        (12, &["двенадцать", "twelve", "doce"]),
        (15, &["пятнадцать", "fifteen", "quince"]),
        (20, &["двадцать", "twenty", "veinte"]),
        (25, &["veinticinco"]),
        (30, &["тридцать", "thirty", "treinta"]),
        (40, &["сорок", "forty", "cuarenta"]),
        (45, &["cuarentaicinco"]),
        (50, &["пятьдесят", "fifty", "cincuenta"]),
    ];
    word.parse().ok().or_else(|| WORDS.iter().find(|(_, names)| names.contains(&word)).map(|(n, _)| *n))
}

/// The unit a word stands for; "every morning" is every day, "every Friday" every week.
fn unit(word: &str) -> Option<RepeatUnit> {
    const STEMS: [(RepeatUnit, &[&str]); 6] = [
        (RepeatUnit::Minute, &["минут", "minut"]),
        (RepeatUnit::Hour, &["час", "hour", "hora"]),
        (RepeatUnit::Day, &["день", "дня", "дней", "day", "día", "утр", "вечер", "morning", "evening", "mañana", "tarde", "noche"]),
        (
            RepeatUnit::Week,
            &[
                "недел", "week", "semana", "понедельник", "вторник", "сред", "четверг", "пятниц", "суббот", "воскресень", "monday",
                "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "lunes", "martes", "miércoles", "jueves",
                "viernes", "sábado", "domingo",
            ],
        ),
        (RepeatUnit::Month, &["месяц", "month", "mes"]),
        (RepeatUnit::Year, &["год", "year", "año"]),
    ];
    STEMS.iter().find(|(_, stems)| stems.iter().any(|s| word.starts_with(s))).map(|(u, _)| *u)
}

/// The interval in words such as "примерно каждые два часа" or "every other day".
/// None as soon as a word is not understood: then the model's own reading counts.
/// A guess here could remind every minute instead of every forty.
fn interval(words: &str) -> Option<(i64, RepeatUnit)> {
    let said = tokens(words);
    for w in &said {
        match w.as_str() {
            "ежечасно" | "hourly" => return Some((1, RepeatUnit::Hour)),
            "ежедневно" | "daily" | "diariamente" => return Some((1, RepeatUnit::Day)),
            "еженедельно" | "weekly" | "semanalmente" => return Some((1, RepeatUnit::Week)),
            "ежемесячно" | "monthly" | "mensualmente" => return Some((1, RepeatUnit::Month)),
            "ежегодно" | "yearly" | "annually" | "anualmente" => return Some((1, RepeatUnit::Year)),
            _ => {}
        }
    }
    let from = said.iter().position(|w| w.starts_with("кажд") || matches!(w.as_str(), "every" | "cada" | "раз"))?;
    let mut every: Option<i64> = None;
    let mut half = false; // "two and a half hours"
    // The first unit after "every": "every day at 3 hours" is a day.
    for (i, w) in said.iter().enumerate().skip(from + 1) {
        let next = said.get(i + 1).map(String::as_str);
        if let Some(n) = number(w) {
            every = match every {
                None => Some(n),
                Some(tens) if (20..60).contains(&tens) && tens % 10 == 0 && n < 10 => Some(tens + n), // "сорок пять"
                Some(_) => return None, // "1,5"
            };
        } else if let Some(u) = unit(w) {
            let and_a_half = next == Some("and") && matches!(said.get(i + 2).map(String::as_str), Some("a" | "half"));
            return match (u, every) {
                (RepeatUnit::Hour, Some(n)) if half => Some((60 * n + 30, RepeatUnit::Minute)),
                _ if half => None,
                (RepeatUnit::Hour, None) if and_a_half => Some((90, RepeatUnit::Minute)),
                _ if and_a_half => None,
                (u, n) => Some((n.unwrap_or(1), u)),
            };
        } else {
            match w.as_str() {
                "с" if next == Some("половиной") => half = true,
                "половиной" => {}
                "and" if next == Some("a") && said.get(i + 2).is_some_and(|w| w == "half") && every.is_some() => half = true,
                "half" if half => {}
                "полчаса" => return Some((30, RepeatUnit::Minute)),
                "полтора" | "полторы" if next.is_some_and(|n| n.starts_with("час")) => return Some((90, RepeatUnit::Minute)),
                "half" | "media" => {
                    let hour = said.iter().skip(i + 1).find(|w| !matches!(w.as_str(), "a" | "an"));
                    return hour.filter(|w| unit(w) == Some(RepeatUnit::Hour)).map(|_| (30, RepeatUnit::Minute));
                }
                "a" | "an" | "в" | "примерно" | "приблизительно" | "где" | "то" | "около" | "about" | "around" | "roughly" => {}
                _ => return None,
            }
        }
    }
    None
}

/// "В три часа дня" as 03:00, or "at 10" as 22:00. None: nothing to correct.
fn half_of_day(words: &str, time: &str) -> Option<String> {
    let (hour, minute) = time.split_once(':')?;
    let hour: u8 = hour.parse().ok()?;
    let said: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).collect();
    let says = |list: &[&str]| said.iter().any(|w| list.contains(w));
    let pm = says(&["pm", "evening", "afternoon", "вечера", "вечером", "noche"])
        || words.contains("la tarde") // not "más tarde", later
        || said.iter().any(|w| w.strip_suffix("pm").is_some_and(|n| n.parse::<u8>().is_ok()))
        || words.contains("p.m.")
        || (says(&["дня"]) && !says(&["утра"]) && hour < 7);
    let right = match hour {
        1..=11 if pm => hour + 12,
        13..=23 if !pm && says(&[&(hour - 12).to_string()]) && !says(&[&hour.to_string()]) => hour - 12,
        _ => return None,
    };
    Some(format!("{right:02}:{minute}"))
}

/// The same in the format of Apple's model, which needs names instead of letters.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedSpoken {
    when: String,
    again: String,
    kind: SpokenWhen,
    day: String,
    month: i64,
    day_of_month: i64,
    /// -1: not said.
    hour: i64,
    minute: i64,
    amount: i64,
    unit: String,
    every: i64,
    every_unit: String,
}

impl NamedSpoken {
    pub fn checked(mut self, text: &str) -> Spoken {
        if let (true, Some((every, unit))) = (says_again(text), interval(text)) {
            (self.every, self.every_unit, self.again) = (every, unit.as_str().into(), text.into());
        }
        let again = says_again(text) && !self.again.is_empty();
        let day = match self.day.as_str() {
            "none" => String::new(),
            "date" => format!("{:02}-{:02}", self.month, self.day_of_month),
            "today" | "tomorrow" | "aftertomorrow" => self.day,
            weekday => weekday.chars().take(3).collect(),
        };
        let time = if (0..24).contains(&self.hour) { format!("{:02}:{:02}", self.hour, self.minute.clamp(0, 59)) } else { String::new() };
        Spoken {
            time_words: self.when,
            repeat_words: if again { self.again } else { String::new() },
            repeat: if again { self.every_unit } else { String::new() },
            every: self.every,
            // And it sees no request in "remind me every day to stretch".
            when: if again && self.kind == SpokenWhen::None { SpokenWhen::Clock } else { self.kind },
            amount: self.amount,
            unit: self.unit,
            day,
            time,
        }
        .checked(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn madrid() -> TimeZone {
        TimeZone::get("Europe/Madrid").unwrap()
    }
    fn ms(s: &str) -> i64 {
        madrid().to_timestamp(s.parse().unwrap()).unwrap().as_millisecond()
    }

    fn spoken(s: Spoken) -> Option<(String, Option<Repeat>)> {
        s.resolve_in(&madrid(), ms("2026-12-12T21:40"))
    }
    fn delay(amount: i64, unit: &str) -> Spoken {
        Spoken { time_words: "x".into(), when: SpokenWhen::Delay, amount, unit: unit.into(), ..Default::default() }
    }
    fn clock(day: &str, time: &str) -> Spoken {
        Spoken { time_words: "x".into(), when: SpokenWhen::Clock, day: day.into(), time: time.into(), ..Default::default() }
    }

    #[test]
    fn spoken_delay_counts_from_the_recording() {
        let at = |s| spoken(s).map(|(start, _)| start).unwrap_or_default();
        assert_eq!(at(delay(30, "minute")), "2026-12-12T22:10:00");
        assert_eq!(at(delay(3, "hour")), "2026-12-13T00:40:00");
        assert_eq!(at(delay(2, "week")), "2026-12-26T21:40:00");
        assert_eq!(at(Spoken { time: "10:00".into(), ..delay(2, "day") }), "2026-12-14T10:00:00");
        let guess = Spoken { time_words: String::new(), ..delay(2, "hour") };
        for bad in [guess, delay(0, "minute"), delay(5000, "day"), delay(1, "decade"), Spoken::default()] {
            assert_eq!(spoken(bad), None);
        }
    }

    #[test]
    fn spoken_clock_fills_in_what_was_not_said() {
        let at = |s| spoken(s).map(|(start, _)| start).unwrap_or_default();
        assert_eq!(at(clock("mon", "18:30")), "2026-12-14T18:30:00");
        assert_eq!(at(clock("mon", "")), "2026-12-14T09:00:00");
        for (day, date) in [
            ("tomorrow", "2026-12-13"),
            ("aftertomorrow", "2026-12-14"),
            ("sat", "2026-12-12"),
            ("sun", "2026-12-13"),
            ("12-25", "2026-12-25"),
            ("25-12", "2026-12-25"),
            ("25.12", "2026-12-25"),
            ("today", "2026-12-12"),
            ("01-05", "2027-01-05"),
        ] {
            assert_eq!(at(clock(day, "23:00")), format!("{date}T23:00:00"), "{day}");
        }
        assert_eq!(at(clock("sat", "09:00")), "2026-12-19T09:00:00", "this Saturday's 9:00 has passed");
        assert_eq!(at(clock("", "22:00")), "2026-12-12T22:00:00", "still ahead today");
        assert_eq!(at(clock("", "09:00")), "2026-12-13T09:00:00", "today it has passed");
        assert_eq!(spoken(clock("", "")), None);
        assert_eq!(spoken(clock("soon", "x")), None);
    }

    #[test]
    fn spoken_lead_time_counts_back_from_the_event() {
        let before = |amount, unit: &str, event: Spoken| {
            let s = Spoken { when: SpokenWhen::Before, amount, unit: unit.into(), ..event };
            spoken(s).map(|(start, _)| start).unwrap_or_default()
        };
        assert_eq!(before(1, "hour", clock("thu", "12:00")), "2026-12-17T11:00:00");
        assert_eq!(before(1, "day", clock("fri", "")), "2026-12-17T09:00:00");
        assert_eq!(before(1, "hour", clock("", "")), "", "before what?");
    }

    #[test]
    fn a_repeat_without_an_hour_still_starts() {
        let every = |unit: &str, every| Spoken {
            time_words: "x".into(),
            repeat_words: "y".into(),
            when: SpokenWhen::Clock,
            repeat: unit.into(),
            every,
            ..Default::default()
        };
        assert_eq!(spoken(every("day", 1)).unwrap().0, "2026-12-13T09:00:00");
        assert_eq!(spoken(every("week", 1)).unwrap().0, "2026-12-13T09:00:00");
        assert_eq!(spoken(every("hour", 3)).unwrap().0, "2026-12-13T00:40:00");
        assert_eq!(spoken(every("minute", 30)).unwrap().0, "2026-12-12T22:10:00");
        assert_eq!(spoken(Spoken { repeat_words: String::new(), ..every("day", 1) }), None, "nothing said, nothing set");
    }

    #[test]
    fn spoken_repeat() {
        let s = Spoken { repeat_words: "y".into(), repeat: "week".into(), every: 1, ..clock("mon", "10:00") };
        assert_eq!(spoken(s).unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Week }));
        let s = Spoken { repeat_words: "y".into(), repeat: "hour".into(), every: 0, ..delay(2, "hour") };
        assert_eq!(spoken(s).unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Hour }));
        let s = Spoken { repeat: "hour".into(), ..delay(2, "hour") };
        assert_eq!(spoken(s).unwrap().1, None);
    }

    #[test]
    fn repairs_what_small_models_leave_out() {
        let resolve = |s: Spoken, text: &str| spoken(s.checked(text));
        let hourly = Spoken { time_words: "every hour".into(), repeat_words: "every hour".into(), ..delay(1, "hour") };
        assert_eq!(resolve(hourly, "Remind me every hour").unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Hour }));
        let friday = Spoken { repeat_words: "каждую пятницу".into(), ..clock("fri", "18:00") };
        assert_eq!(resolve(friday, "Каждую пятницу в 18:00").unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Week }));
        let unquoted = Spoken { time_words: String::new(), repeat: "day".into(), every: 1, ..clock("", "") };
        assert_eq!(resolve(unquoted.clone(), "напоминай каждый день").unwrap().0, "2026-12-13T09:00:00");
        assert_eq!(resolve(unquoted, "напомни про отчёт"), None, "an invented repeat");
        let vague = Spoken { repeat_words: "каждые несколько дней".into(), ..clock("tomorrow", "10:00") };
        assert_eq!(resolve(vague, "напоминай каждые несколько дней"), Some(("2026-12-13T09:00:00".into(), None)), "no guess");
    }

    #[test]
    fn interval_is_read_from_the_words() {
        use RepeatUnit::*;
        for (words, want) in [
            ("примерно каждый час", Some((1, Hour))),
            ("каждые два часа", Some((2, Hour))),
            ("раз в 3 часа", Some((3, Hour))),
            ("каждые полчаса", Some((30, Minute))),
            ("каждые полтора часа", Some((90, Minute))),
            ("каждые 15 минут", Some((15, Minute))),
            ("раз в две недели", Some((2, Week))),
            ("каждую пятницу в 18:00", Some((1, Week))),
            ("каждый день в 3 часа", Some((1, Day))),
            ("каждое утро", Some((1, Day))),
            ("каждый месяц", Some((1, Month))),
            ("каждый год", Some((1, Year))),
            ("every year on 25 December", Some((1, Year))),
            ("cada dos años", Some((2, Year))),
            ("annually", Some((1, Year))),
            ("every half an hour", Some((30, Minute))),
            ("every hour and a half", Some((90, Minute))),
            ("every other day", Some((2, Day))),
            ("every Monday at 10", Some((1, Week))),
            ("cada dos horas", Some((2, Hour))),
            ("cada media hora", Some((30, Minute))),
            ("каждые сорок минут", Some((40, Minute))),
            ("каждые сорок пять минут", Some((45, Minute))),
            ("every twenty-five minutes", Some((25, Minute))),
            ("каждые семь дней", Some((7, Day))),
            ("раз в день", Some((1, Day))),
            ("каждую вторую среду", Some((2, Week))),
            ("ежедневно в 9", Some((1, Day))),
            ("каждые два с половиной часа", Some((150, Minute))),
            ("every two and a half hours", Some((150, Minute))),
            ("every two and a half days", None),
            ("every 1.5 hours", None),
            ("каждые сто минут", None),
            ("каждые несколько минут", None),
            ("каждое 5 число", None),
            ("каждый раз", None),
            ("every", None),
            ("every now and then", None),
            ("завтра", None),
        ] {
            assert_eq!(interval(words), want, "{words}");
        }
    }

    #[test]
    fn repeats_can_start_tomorrow() {
        let said = |s: Spoken, text: &str| spoken(s.checked(text)).unwrap();
        let unfinished = Spoken { time_words: "завтра".into(), repeat_words: "примерно каждый час".into(), ..clock("tomorrow", "") };
        let want = ("2026-12-13T09:00:00".to_string(), Some(Repeat { every: 1, unit: RepeatUnit::Hour }));
        assert_eq!(said(unfinished, "убраться завтра, напоминай каждый час"), want);
        let as_delay = Spoken { time_words: "tomorrow every hour".into(), repeat_words: "every hour".into(), ..delay(1, "hour") };
        assert_eq!(said(as_delay, "remind me tomorrow every hour"), want);
        assert!(says_tomorrow("mañana cada dos horas") && !says_tomorrow("por la mañana") && !says_tomorrow("послезавтра"));
    }

    #[test]
    fn hours_are_in_the_right_half_of_the_day() {
        assert_eq!(half_of_day("в три часа дня", "03:00").as_deref(), Some("15:00"));
        assert_eq!(half_of_day("every monday at 10", "22:00").as_deref(), Some("10:00"));
        assert_eq!(half_of_day("at 8:30pm", "08:30").as_deref(), Some("20:30"));
        assert_eq!(half_of_day("a las ocho de la tarde", "08:00").as_deref(), Some("20:00"));
        assert_eq!(half_of_day("más tarde, a las 9", "09:00"), None);
        assert_eq!(half_of_day("через два дня в 5 утра", "05:00"), None);
        assert_eq!(half_of_day("at 8 pm", "08:00").as_deref(), Some("20:00"));
        for (words, time) in [("в 22:00", "22:00"), ("at 10 pm", "22:00"), ("завтра вечером", "19:00"), ("в 9 утра", "09:00"), ("noon", "12:00"), ("", "")] {
            assert_eq!(half_of_day(words, time), None, "{words}");
        }
    }

    /// An answer of Apple's model with these fields; the others say nothing.
    fn named(when: &str, kind: SpokenWhen, day: &str) -> NamedSpoken {
        NamedSpoken {
            when: when.into(),
            again: String::new(),
            kind,
            day: day.into(),
            month: 0,
            day_of_month: 0,
            hour: -1,
            minute: 0,
            amount: 0,
            unit: "none".into(),
            every: 0,
            every_unit: "none".into(),
        }
    }

    #[test]
    fn named_answers_mean_the_same() {
        use SpokenWhen::*;
        let resolve = |s: NamedSpoken, text: &str| spoken(s.checked(text));
        let once = |at: &str| Some((format!("2026-12-{at}:00"), Option::None));
        let christmas = NamedSpoken { month: 12, day_of_month: 25, hour: 10, ..named("on 25 December", Clock, "date") };
        assert_eq!(resolve(christmas, "Remind me on 25 December at 10 to call grandma"), once("25T10:00"));
        // As it has answered.
        let weekly = NamedSpoken { again: "tomorrow".into(), every: 1, every_unit: "week".into(), ..named("tomorrow", Clock, "tomorrow") };
        assert_eq!(resolve(weekly, "Remind me tomorrow to book a dentist"), once("13T09:00"), "an invented repeat");
        let unseen = NamedSpoken { again: "every other day".into(), ..named("every other day", None, "none") };
        let want = Some(Repeat { every: 2, unit: RepeatUnit::Day });
        assert_eq!(resolve(unseen, "Remind me every other day to water the plants").unwrap().1, want);
    }

    #[test]
    fn inventions_do_not_count() {
        use SpokenWhen::*;
        let resolve = |s: NamedSpoken, text: &str| spoken(s.checked(text)).unwrap();
        // As it has answered.
        let monday = NamedSpoken { again: "every Monday".into(), every: 1, every_unit: "week".into(), ..named("tomorrow every hour", Clock, "tomorrow") };
        let hourly = Some(Repeat { every: 1, unit: RepeatUnit::Hour });
        assert_eq!(resolve(monday, "Remind me tomorrow every hour to check the server"), ("2026-12-13T09:00:00".into(), hourly));
        let pm = NamedSpoken { hour: 20, ..named("every two days at 8 pm", Clock, "monday") };
        assert_eq!(resolve(pm, "Starting Monday at 8 remind me every two days to water the plants").0, "2026-12-14T08:00:00");
        let hour = NamedSpoken { hour: 20, ..named("on Friday", Clock, "friday") };
        assert_eq!(resolve(hour, "Remind me on Friday to call Tom").0, "2026-12-18T09:00:00");
    }

    #[test]
    fn misread_words_are_read_again() {
        use SpokenWhen::*;
        let resolve = |s: NamedSpoken, text: &str| spoken(s.checked(text)).map(|(at, _)| at[8..16].to_string()).unwrap_or_default();
        let dentist = NamedSpoken { amount: 2, unit: "minute".into(), hour: 14, ..named("two hours before", Delay, "wednesday") };
        assert_eq!(resolve(dentist, "Dentist on Wednesday at 4 pm, remind me two hours before"), "16T14:00");
        let wrong_unit = NamedSpoken { amount: 2, unit: "minute".into(), ..named("en dos horas", Delay, "none") };
        assert_eq!(resolve(wrong_unit, "Recuérdame en dos horas llamar a Carlos"), "12T23:40");
        assert_eq!(resolve(named("on Friday evening", Clock, "friday"), "Remind me on Friday evening to pay rent"), "18T19:00");
        assert_eq!(resolve(named("mañana a las 9", Clock, "monday"), "Recuérdame mañana a las 9 llamar a Luis"), "13T09:00");
        let after = named("the day after tomorrow", Clock, "aftertomorrow");
        assert_eq!(resolve(after, "Remind me the day after tomorrow to call"), "14T09:00");
        // The meeting's hour is not the reminder's.
        let tomorrow = named("tomorrow morning", Clock, "tomorrow");
        assert_eq!(resolve(tomorrow, "Meeting at 5 pm on Monday, remind me tomorrow morning to prepare"), "13T09:00");
    }

    #[test]
    fn delays_in_russian_are_read_from_the_words_too() {
        let checked = |words: &str| {
            let s = Spoken { time_words: words.into(), ..delay(7, "month") }.checked(words);
            (s.amount, s.unit)
        };
        assert_eq!(checked("через полтора часа"), (90, "minute".into()));
        assert_eq!(checked("Через три дня в 10"), (3, "day".into()));
        assert_eq!(checked("через пару часов"), (7, "month".into()), "not understood, left alone");
    }

    #[test]
    fn the_day_in_the_words() {
        for (words, day) in [
            ("в воскресенье", Some("sun")), ("next friday", Some("fri")), ("cada lunes a las 9", Some("mon")), ("послезавтра в 15:00", Some("aftertomorrow")),
            ("25 декабря в полдень", Some("12-25")), ("december 5 at 10", Some("12-05")), ("el 3 de mayo", Some("05-03")),
            ("may the server rest on monday", Some("mon")), ("monday or tuesday", None), ("завтра", None), ("средний", None), ("", None),
        ] {
            assert_eq!(day_in(words).as_deref(), day, "{words}");
        }
        assert_eq!(length_in("поставил чай, напомни через 25 минут"), Some((25, RepeatUnit::Minute)));
        assert_eq!(length_in("begin again"), None);
    }

    #[test]
    fn one_named_hour() {
        assert_eq!(hour_in("dentista a las 9:30, recuérdamelo una hora antes").as_deref(), Some("09:30"));
        assert_eq!(hour_in("train at 8pm.").as_deref(), Some("20:00"));
        for none in ["at 5 or at 6", "look at Tom", "at 25", ""] {
            assert_eq!(hour_in(none), None, "{none}");
        }
    }
}

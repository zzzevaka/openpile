//! Reminders: a local wall-clock start and an optional repeat.
//!
//! The start has no time zone on purpose: "daily at 9:00" means 9:00 wherever
//! the user is, and the same record means the same on another device. Every
//! occurrence is computed from the start, so "monthly on the 31st" goes
//! 31 Jan, 28 Feb, 31 Mar without drifting.

use jiff::civil::{Date, DateTime, Time};
use jiff::{tz::TimeZone, Span, Timestamp};
use serde::{Deserialize, Serialize};

pub const MAX_EVERY: u32 = 999;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
}

impl RepeatUnit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "minute" => Some(Self::Minute),
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            _ => None,
        }
    }
    /// At least as long as the real unit: an estimate with it never overshoots.
    fn max_ms(&self) -> i64 {
        const HOUR: i64 = 3_600_000;
        match self {
            Self::Minute => HOUR / 60,
            Self::Hour => HOUR,
            Self::Day => 25 * HOUR,
            Self::Week => (7 * 24 + 1) * HOUR,
            Self::Month => (31 * 24 + 1) * HOUR,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub every: u32,
    pub unit: RepeatUnit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    /// "2026-12-13T09:00", optionally with seconds, local time.
    pub start: String,
    pub repeat: Option<Repeat>,
    /// Next occurrence, UTC ms. None: a one-time reminder that has passed.
    pub next_at: Option<i64>,
}

impl Reminder {
    /// None if the start is not a date and time or the interval is out of range.
    pub fn new(start: &str, repeat: Option<Repeat>, now: i64) -> Option<Self> {
        start.parse::<DateTime>().ok()?;
        if repeat.is_some_and(|r| r.every == 0 || r.every > MAX_EVERY) {
            return None;
        }
        let mut r = Self { start: start.into(), repeat, next_at: None };
        r.next_at = r.occurrences(now, 1).first().copied();
        Some(r)
    }

    /// Up to `count` occurrences later than `after` (UTC ms), in the system time zone.
    pub fn occurrences(&self, after: i64, count: usize) -> Vec<i64> {
        self.occurrences_in(&TimeZone::system(), after, count)
    }

    fn occurrences_in(&self, tz: &TimeZone, after: i64, count: usize) -> Vec<i64> {
        let Ok(start) = self.start.parse::<DateTime>() else { return vec![] };
        let Ok(first) = tz.to_timestamp(start) else { return vec![] };
        let first_ms = first.as_millisecond();
        let Some(repeat) = self.repeat else {
            return if first_ms > after { vec![first_ms] } else { vec![] };
        };
        // One step back covers a start inside a clock change.
        let mut k = ((after - first_ms) / (repeat.unit.max_ms() * i64::from(repeat.every)) - 1).max(0);
        let mut out = Vec::new();
        while out.len() < count {
            let Some(at) = nth(tz, start, first, repeat, k) else { break };
            if at > after {
                out.push(at);
            }
            k += 1;
        }
        out
    }
}

fn nth(tz: &TimeZone, start: DateTime, first: Timestamp, repeat: Repeat, k: i64) -> Option<i64> {
    let n = k.checked_mul(i64::from(repeat.every))?;
    let at = match repeat.unit {
        // Minutes and hours pass in real time; the others keep the clock time.
        RepeatUnit::Minute => first.checked_add(Span::new().try_minutes(n).ok()?).ok()?,
        RepeatUnit::Hour => first.checked_add(Span::new().try_hours(n).ok()?).ok()?,
        unit => {
            let span = match unit {
                RepeatUnit::Day => Span::new().try_days(n),
                RepeatUnit::Week => Span::new().try_weeks(n),
                _ => Span::new().try_months(n),
            };
            tz.to_timestamp(start.checked_add(span.ok()?).ok()?).ok()?
        }
    };
    Some(at.as_millisecond())
}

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
    /// Repairs what small models get wrong although the words are there. `text`: the note.
    pub fn checked(mut self, text: &str) -> Self {
        let text = text.to_lowercase();
        const AGAIN: [&str; 13] = [
            "кажд", "раз в ", "ежечасн", "ежедневн", "еженедельн", "ежемесячн", "every ", "hourly", "daily", "weekly", "monthly", "cada ",
            "diariamente",
        ];
        if self.when != SpokenWhen::None && AGAIN.iter().any(|w| text.contains(w)) {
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
        // "Tomorrow every two hours" reported as a delay of two hours.
        if self.when == SpokenWhen::Delay && says_tomorrow(&self.time_words) {
            self.when = SpokenWhen::Clock;
            self.day = "tomorrow".into();
        }
        if self.when != SpokenWhen::Delay {
            self.time = half_of_day(&self.time_words.to_lowercase(), &self.time).unwrap_or(self.time);
        }
        self
    }

    /// Start and repeat for `Reminder::new`, counted from the moment of the recording
    /// (UTC ms). None if there is no request or it makes no sense.
    pub fn resolve(&self, recorded_at: i64) -> Option<(String, Option<Repeat>)> {
        self.resolve_in(&TimeZone::system(), recorded_at)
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
            _ => return None,
        })
    }
}

fn tokens(words: &str) -> Vec<String> {
    words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

pub fn says_tomorrow(words: &str) -> bool {
    let said = tokens(words);
    said.iter().enumerate().any(|(i, w)| match w.as_str() {
        "завтра" | "tomorrow" => true,
        "mañana" => i == 0 || said[i - 1] != "la", // "por la mañana" is the morning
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
    const STEMS: [(RepeatUnit, &[&str]); 5] = [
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
    ];
    STEMS.iter().find(|(_, stems)| stems.iter().any(|s| word.starts_with(s))).map(|(u, _)| *u)
}

/// The interval in words such as "примерно каждые два часа" or "every other day".
/// None as soon as a word is not understood: then the model's own reading counts.
/// A guess here could remind every minute instead of every forty.
pub fn interval(words: &str) -> Option<(i64, RepeatUnit)> {
    let said = tokens(words);
    for w in &said {
        match w.as_str() {
            "ежечасно" | "hourly" => return Some((1, RepeatUnit::Hour)),
            "ежедневно" | "daily" | "diariamente" => return Some((1, RepeatUnit::Day)),
            "еженедельно" | "weekly" | "semanalmente" => return Some((1, RepeatUnit::Week)),
            "ежемесячно" | "monthly" | "mensualmente" => return Some((1, RepeatUnit::Month)),
            _ => {}
        }
    }
    let from = said.iter().position(|w| w.starts_with("кажд") || matches!(w.as_str(), "every" | "cada" | "раз"))?;
    let mut every: Option<i64> = None;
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
                (RepeatUnit::Hour, None) if and_a_half => Some((90, RepeatUnit::Minute)),
                _ if and_a_half => None,
                (u, n) => Some((n.unwrap_or(1), u)),
            };
        } else {
            match w.as_str() {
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

/// UTC ms of a local date and time.
pub fn local_ms(at: &str) -> Option<i64> {
    Some(TimeZone::system().to_timestamp(at.parse::<DateTime>().ok()?).ok()?.as_millisecond())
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
    fn local(at: i64) -> String {
        madrid().to_datetime(Timestamp::from_millisecond(at).unwrap()).strftime("%Y-%m-%dT%H:%M").to_string()
    }
    fn next(start: &str, repeat: Option<(u32, RepeatUnit)>, after: &str, n: usize) -> Vec<String> {
        let repeat = repeat.map(|(every, unit)| Repeat { every, unit });
        let r = Reminder { start: start.into(), repeat, next_at: None };
        r.occurrences_in(&madrid(), ms(after), n).into_iter().map(local).collect()
    }

    #[test]
    fn one_time_fires_once() {
        assert_eq!(next("2026-12-13T09:00", None, "2026-12-12T20:00", 5), ["2026-12-13T09:00"]);
        assert!(next("2026-12-13T09:00", None, "2026-12-13T09:00", 5).is_empty());
    }

    #[test]
    fn repeats_from_the_start_even_years_later() {
        let day = Some((1, RepeatUnit::Day));
        assert_eq!(next("2026-12-13T09:00", day, "2026-12-01T00:00", 2), ["2026-12-13T09:00", "2026-12-14T09:00"]);
        assert_eq!(next("2016-01-01T09:00", day, "2026-12-12T09:00", 1), ["2026-12-13T09:00"]);
        assert_eq!(next("2016-01-31T09:00", Some((1, RepeatUnit::Month)), "2026-12-12T10:00", 1), ["2026-12-31T09:00"]);
        assert_eq!(next("2026-12-07T09:00", Some((2, RepeatUnit::Week)), "2026-12-12T10:00", 1), ["2026-12-21T09:00"]);
    }

    #[test]
    fn month_end_does_not_drift() {
        let m = next("2027-01-31T09:00", Some((1, RepeatUnit::Month)), "2027-01-31T10:00", 3);
        assert_eq!(m, ["2027-02-28T09:00", "2027-03-31T09:00", "2027-04-30T09:00"]);
    }

    #[test]
    fn daily_keeps_the_clock_time_over_dst_and_hourly_real_hours() {
        // Clocks go forward on 28 March 2027 at 02:00.
        let d = next("2027-03-27T09:00", Some((1, RepeatUnit::Day)), "2027-03-27T10:00", 2);
        assert_eq!(d, ["2027-03-28T09:00", "2027-03-29T09:00"]);
        let m = next("2027-03-28T01:00", Some((30, RepeatUnit::Minute)), "2027-03-28T01:10", 3);
        assert_eq!(m, ["2027-03-28T01:30", "2027-03-28T03:00", "2027-03-28T03:30"]);
        let h = next("2027-03-28T01:00", Some((1, RepeatUnit::Hour)), "2027-03-28T01:00", 2);
        assert_eq!(h, ["2027-03-28T03:00", "2027-03-28T04:00"]);
    }

    /// Saturday, 12 December 2026, 21:40.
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
        for bad in [guess, delay(0, "minute"), delay(5000, "day"), delay(1, "year"), Spoken::default()] {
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
        assert_eq!(resolve(vague, "напоминай каждые несколько дней"), Some(("2026-12-13T10:00:00".into(), None)), "no guess");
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

    #[test]
    fn rejects_bad_input() {
        assert!(Reminder::new("tomorrow", None, 0).is_none());
        assert!(Reminder::new("2026-12-13T09:00", Some(Repeat { every: 0, unit: RepeatUnit::Day }), 0).is_none());
        assert!(Reminder::new("2026-12-13T09:00", None, 0).unwrap().next_at.is_some());
        // "In 15 minutes" comes with seconds.
        assert!(Reminder::new("2026-12-13T09:00:40", None, 0).unwrap().next_at.unwrap() % 60_000 == 40_000);
    }
}

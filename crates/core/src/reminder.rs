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
    Hour,
    Day,
    Week,
    Month,
}

impl RepeatUnit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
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
        // Hours pass in real time; the others keep the clock time.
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
    #[serde(rename = "1_time_words")]
    pub time_words: String,
    #[serde(rename = "2_repeat_words")]
    pub repeat_words: String,
    #[serde(rename = "3_when")]
    pub when: SpokenWhen,
    #[serde(rename = "4_amount")]
    pub amount: i64,
    #[serde(rename = "5_unit")]
    pub unit: String,
    /// "2026-12-13" or empty.
    #[serde(rename = "6_date")]
    pub date: String,
    /// "09:00" or empty.
    #[serde(rename = "7_time")]
    pub time: String,
    #[serde(rename = "8_every")]
    pub every: i64,
    /// A `RepeatUnit` or "none".
    #[serde(rename = "9_repeat")]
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

/// Time of day for "tomorrow" and the like.
const MORNING: Time = Time::constant(9, 0, 0, 0);

impl Spoken {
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
        let time = self.time.parse::<Time>().ok();
        let start = match self.when {
            SpokenWhen::None => return None,
            SpokenWhen::Delay => self.after_delay(tz, recorded, time)?,
            SpokenWhen::Clock => self.clock(now, time)?,
            SpokenWhen::Before => self.clock(now, time)?.checked_sub(self.span()?).ok()?,
        };
        let repeat = RepeatUnit::parse(&self.repeat)
            .filter(|_| !self.repeat_words.trim().is_empty())
            .map(|unit| Repeat { every: self.every.clamp(1, i64::from(MAX_EVERY)) as u32, unit });
        Some((start.strftime("%Y-%m-%dT%H:%M:%S").to_string(), repeat))
    }

    fn clock(&self, now: DateTime, time: Option<Time>) -> Option<DateTime> {
        match (self.date.parse::<Date>().ok(), time) {
            (None, None) => None,
            (Some(date), time) => Some(date.to_datetime(time.unwrap_or(MORNING))),
            // Only a time: the next one on the clock.
            (None, Some(time)) => {
                let today = now.date().to_datetime(time);
                if today > now { Some(today) } else { today.checked_add(Span::new().days(1)).ok() }
            }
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

/// UTC ms of a local date and time.
pub fn local_ms(at: &str) -> Option<i64> {
    Some(TimeZone::system().to_timestamp(at.parse::<DateTime>().ok()?).ok()?.as_millisecond())
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("понедельник", "lunes"),
    ("вторник", "martes"),
    ("среда", "miércoles"),
    ("четверг", "jueves"),
    ("пятница", "viernes"),
    ("суббота", "sábado"),
    ("воскресенье", "domingo"),
];

/// "2026-12-12 21:40, Saturday" and the two weeks after it, for the prompt: the
/// model reads a weekday's date there instead of working it out.
pub fn calendar(at: i64) -> (String, String) {
    let now = TimeZone::system().to_datetime(Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH));
    let days = (0..14)
        .filter_map(|n| now.date().checked_add(Span::new().days(n)).ok())
        .map(|d| {
            // In the languages of the notes: the model mixes up the days otherwise.
            let (ru, es) = WEEKDAYS[d.weekday().to_monday_zero_offset() as usize];
            format!("{} {ru}, {es}", d.strftime("%Y-%m-%d %A,"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    (now.strftime("%Y-%m-%d %H:%M, %A").to_string(), days)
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
    fn clock(date: &str, time: &str) -> Spoken {
        Spoken { time_words: "x".into(), when: SpokenWhen::Clock, date: date.into(), time: time.into(), ..Default::default() }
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
        assert_eq!(at(clock("2026-12-14", "18:30")), "2026-12-14T18:30:00");
        assert_eq!(at(clock("2026-12-14", "")), "2026-12-14T09:00:00");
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
        assert_eq!(before(1, "hour", clock("2026-12-17", "12:00")), "2026-12-17T11:00:00");
        assert_eq!(before(1, "day", clock("2026-12-18", "")), "2026-12-17T09:00:00");
        assert_eq!(before(1, "hour", clock("", "")), "", "before what?");
    }

    #[test]
    fn calendar_names_the_days() {
        let (now, days) = calendar(local_ms("2026-12-12T21:40").unwrap());
        assert_eq!(now, "2026-12-12 21:40, Saturday");
        assert_eq!(days.lines().nth(1), Some("2026-12-13 Sunday, воскресенье, domingo"));
        assert_eq!(days.lines().count(), 14);
    }

    #[test]
    fn spoken_repeat() {
        let s = Spoken { repeat_words: "y".into(), repeat: "week".into(), every: 1, ..clock("2026-12-14", "10:00") };
        assert_eq!(spoken(s).unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Week }));
        let s = Spoken { repeat_words: "y".into(), repeat: "hour".into(), every: 0, ..delay(2, "hour") };
        assert_eq!(spoken(s).unwrap().1, Some(Repeat { every: 1, unit: RepeatUnit::Hour }));
        let s = Spoken { repeat: "hour".into(), ..delay(2, "hour") };
        assert_eq!(spoken(s).unwrap().1, None);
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

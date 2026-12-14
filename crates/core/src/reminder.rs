//! Reminders: a local wall-clock start and an optional repeat.
//!
//! The start has no time zone on purpose: "daily at 9:00" means 9:00 wherever
//! the user is, and the same record means the same on another device. Every
//! occurrence is computed from the start, so "monthly on the 31st" goes
//! 31 Jan, 28 Feb, 31 Mar without drifting.

use jiff::civil::DateTime;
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
    Year,
}

impl RepeatUnit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Minute => "minute",
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "minute" => Some(Self::Minute),
            "hour" => Some(Self::Hour),
            "day" => Some(Self::Day),
            "week" => Some(Self::Week),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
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
            Self::Year => (366 * 24 + 1) * HOUR,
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

    /// Up to `count` occurrences later than `after` (UTC ms), in the user's time zone.
    pub fn occurrences(&self, after: i64, count: usize) -> Vec<i64> {
        self.occurrences_in(&crate::zone(), after, count)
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
                RepeatUnit::Year => Span::new().try_years(n),
                _ => Span::new().try_months(n),
            };
            tz.to_timestamp(start.checked_add(span.ok()?).ok()?).ok()?
        }
    };
    Some(at.as_millisecond())
}

/// UTC ms of a local date and time.
pub fn local_ms(at: &str) -> Option<i64> {
    Some(crate::zone().to_timestamp(at.parse::<DateTime>().ok()?).ok()?.as_millisecond())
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
        let y = next("2024-02-29T09:00", Some((1, RepeatUnit::Year)), "2026-12-12T10:00", 2);
        assert_eq!(y, ["2027-02-28T09:00", "2028-02-29T09:00"], "29 February comes back");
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
    #[test]
    fn rejects_bad_input() {
        assert!(Reminder::new("tomorrow", None, 0).is_none());
        assert!(Reminder::new("2026-12-13T09:00", Some(Repeat { every: 0, unit: RepeatUnit::Day }), 0).is_none());
        assert!(Reminder::new("2026-12-13T09:00", None, 0).unwrap().next_at.is_some());
        // "In 15 minutes" comes with seconds.
        assert!(Reminder::new("2026-12-13T09:00:40", None, 0).unwrap().next_at.unwrap() % 60_000 == 40_000);
    }
}

//! When a reminder is due, read from words: `20 min`, `1h 30m`, `18:30`, `tomorrow 9:00`, `2027-01-05 08:00`. Pure: the
//! time now comes from the caller. `turns.rs` keeps the reminders, on lines of their own, and the engine rings them.

use jiff::civil::{Date, Time};
use jiff::{ToSpan, ZonedDateTime};

/// The nearest and the furthest a reminder may be, in milliseconds.
const NEAREST: f64 = 10_000.0;
const FURTHEST: f64 = 366.0 * DAY;
const DAY: f64 = 86_400_000.0;
/// The most words a time is made of: `tomorrow at 9 : 00`, `1 day 2 hours 30 minutes`.
const MAX_WORDS: usize = 7;

/// The moment these words name, in Unix milliseconds. None for what is no time, or too near or far.
pub fn when(words: &str, now: &ZonedDateTime) -> Option<u64> {
    let words = words.trim().to_lowercase();
    let words = words.trim_end_matches(['.', ',', ':']);
    let at = now.timestamp().as_millisecond() as f64;
    let due = match words.strip_prefix("in ").map(str::trim) {
        Some(long) => at + span(long)?,
        None => match span(words) {
            Some(long) => at + long,
            None => moment(words, now)?.timestamp().as_millisecond() as f64,
        },
    };
    (NEAREST..=FURTHEST).contains(&(due - at)).then_some(due as u64)
}

/// A moment in words, for a line that is read elsewhere: `31 December, 18:30`.
pub fn told(due: u64) -> String {
    let at = i64::try_from(due).ok().and_then(|due| jiff::Timestamp::from_millisecond(due).ok()).unwrap_or_default();
    at.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%-d %B, %H:%M").to_string()
}

/// `20m check the oven`: when, as far as the words name a time, and what is left.
pub fn split<'a>(text: &'a str, now: &ZonedDateTime) -> Option<(u64, &'a str)> {
    let text = text.trim();
    let ends = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(at, _)| at).chain([text.len()]);
    let ends = ends.filter(|end| !text[..*end].ends_with(char::is_whitespace));
    let read = |end: usize| Some((when(&text[..end], now)?, text[end..].trim()));
    ends.take(MAX_WORDS).filter_map(read).last()
}

/// How long `1 hour 30 minutes`, `90s` or `half an hour` is, in milliseconds.
fn span(words: &str) -> Option<f64> {
    if matches!(words, "half an hour" | "half hour") {
        return Some(30.0 * 60_000.0);
    }
    let (mut all, mut left) = (0.0, words);
    while !left.is_empty() {
        let end = left.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(left.len());
        let (number, rest) = match left[..end].parse::<f64>() {
            Ok(number) => (number, &left[end..]),
            Err(_) => (1.0, left.strip_prefix("an ").or_else(|| left.strip_prefix("a "))?),
        };
        let rest = rest.trim_start();
        let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
        let unit = match &rest[..end] {
            "s" | "sec" | "secs" | "second" | "seconds" => 1_000.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60_000.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3_600_000.0,
            "d" | "day" | "days" => DAY,
            "w" | "week" | "weeks" => 7.0 * DAY,
            _ => return None,
        };
        all += number * unit;
        left = rest[end..].trim_start_matches([' ', ',']);
        left = left.strip_prefix("and ").unwrap_or(left).trim_start();
    }
    (all > 0.0).then_some(all)
}

/// The moment a time of day names, today or else tomorrow, or that of a day it names.
fn moment(words: &str, now: &ZonedDateTime) -> Option<ZonedDateTime> {
    let (day, rest) = match words.split_once(char::is_whitespace) {
        Some(("tomorrow", rest)) => (Some(now.date().tomorrow().ok()?), rest),
        Some(("today", rest)) => (Some(now.date()), rest),
        Some((day, rest)) if day.parse::<Date>().is_ok() => (day.parse().ok(), rest),
        // As a model may write it: 2027-01-05T08:00.
        None if words.contains('t') => {
            let (day, time) = words.split_once('t')?;
            (Some(day.parse().ok()?), time)
        }
        _ => (None, words),
    };
    let time = clock(rest.trim().trim_start_matches("at ").trim())?;
    let of = |day: Date| day.to_datetime(time).to_zoned_datetime(now.time_zone().clone()).ok();
    match day {
        Some(day) => of(day),
        None => of(now.date()).filter(|then| then > now).or_else(|| of(now.date().checked_add(1.day()).ok()?)),
    }
}

/// `18:30`, `18.30`, `7 pm`.
fn clock(words: &str) -> Option<Time> {
    let half = ["am", "pm"].into_iter().find(|half| words.ends_with(half));
    let words = half.map_or(words, |half| words.trim_end_matches(half).trim());
    let (hour, minute) = words.split_once([':', '.']).or(half.map(|_| (words, "0")))?;
    // Seconds are let go of.
    let minute = minute.split(':').next()?;
    let (hour, minute): (i8, i8) = (hour.trim().parse().ok()?, minute.trim().parse().ok()?);
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some("pm") => hour % 12 + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    Time::new(hour, minute, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> ZonedDateTime {
        "2026-12-31T17:00:00+01:00[Europe/Oslo]".parse().unwrap()
    }

    #[test]
    fn how_long_and_when_are_read() {
        let minutes = |words: &str| {
            let due = when(words, &now())?;
            Some((due as i64 - now().timestamp().as_millisecond()) as f64 / 60_000.0)
        };
        for (words, long) in [
            ("20m", 20.0),
            ("in 20 Minutes", 20.0),
            ("1h 30m", 90.0),
            ("1h30", f64::NAN),
            ("1.5 hours", 90.0),
            ("an hour and 5 minutes", 65.0),
            ("half an hour", 30.0),
            ("90 sec", 1.5),
            ("2 days", 2880.0),
            ("18:30", 90.0),
            ("at 18.30", 90.0),
            ("7 pm", 120.0),
            ("16:00", 23.0 * 60.0),
            ("tomorrow at 9:00", 16.0 * 60.0),
            ("2027-01-01 17:00", 1440.0),
            ("2027-01-01T17:00", 1440.0),
            ("soon", f64::NAN),
            ("", f64::NAN),
            ("5", f64::NAN),
            ("3 s", f64::NAN),
            ("800 days", f64::NAN),
            ("today 16:00", f64::NAN),
            ("25:00", f64::NAN),
            ("13 pm", f64::NAN),
        ] {
            let expected = (!long.is_nan()).then_some(long);
            assert_eq!(minutes(words), expected, "{words}");
        }
    }

    #[test]
    fn what_to_remind_of_is_what_follows_the_time() {
        let of = |text: &'static str| {
            split(text, &now()).map(|(due, what)| ((due as i64 - now().timestamp().as_millisecond()) / 60_000, what))
        };
        assert_eq!(of("20m check the oven"), Some((20, "check the oven")));
        assert_eq!(of("1 hour 30 minutes call mum"), Some((90, "call mum")));
        assert_eq!(of("18:30  dinner at 7"), Some((90, "dinner at 7")));
        assert_eq!(of("in 5 min"), Some((5, "")));
        assert_eq!(of("tomorrow 9:00 the dentist"), Some((960, "the dentist")));
        assert_eq!(of("check the oven"), None);
    }
}

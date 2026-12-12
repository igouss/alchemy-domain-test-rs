//! Time: epoch milliseconds, on a clock a story moves, and a symbol in a proof.

use crate::symbolic::backend::{self, Known};
use crate::symbolic::{Int, Symbolic, assume};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::{Add, Sub};
use std::panic::Location;
use std::time::Duration;

/// A moment, in milliseconds since the Unix epoch: an [`Int`], so it is
/// known in a story, a test or production, and a symbol in a proof, where a
/// `decide` that compares `cx.now()` with a deadline is proved for every
/// time. It compares like its milliseconds, and in a proof a comparison
/// branches as an `Int`'s does.
#[derive(Clone, Copy)]
pub struct Timestamp(Int);

const DAY: i64 = 86_400_000;
/// The first moment [`Timestamp::parse`] reads and [`Timestamp::to_iso`]
/// writes back: 0000-01-01T00:00:00.000Z.
const FIRST: i64 = days_from_civil(0, 1, 1) * DAY;
/// The last one: 9999-12-31T23:59:59.999Z.
const LAST: i64 = days_from_civil(10_000, 1, 1) * DAY - 1;

const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn digits(s: &[u8], from: usize, len: usize) -> Option<i64> {
    let part = s.get(from..from + len)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(part).ok()?.parse().ok()
}

impl Timestamp {
    /// The moment `millis` milliseconds after the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Timestamp {
        Timestamp(Int::new(millis))
    }

    /// The moment `millis` milliseconds after the Unix epoch, known or a
    /// symbol a proof reasons about.
    #[must_use]
    pub fn from_int(millis: Int) -> Timestamp {
        Timestamp(millis)
    }

    /// Milliseconds since the Unix epoch. In a proof, reading a symbolic
    /// time out is not followed: it is reported as not supported, as
    /// [`Int::get`] is.
    ///
    /// # Panics
    /// On a symbolic time.
    #[must_use]
    #[track_caller]
    pub fn millis(self) -> i64 {
        match self.0.known() {
            Known::Concrete(millis) => millis,
            Known::Symbolic(_) => backend::unsupported(
                "a symbolic Timestamp read as milliseconds",
                Some(Location::caller()),
            ),
        }
    }

    /// Parse an RFC 3339 time (`2026-01-02T09:00:00Z`, with optional seconds,
    /// fraction and offset) or a date (`2026-01-02`, midnight UTC).
    pub fn parse(text: &str) -> Option<Timestamp> {
        let bytes = text.trim().as_bytes();
        let (year, month, day) = (digits(bytes, 0, 4)?, digits(bytes, 5, 2)?, digits(bytes, 8, 2)?);
        if bytes.get(4) != Some(&b'-')
            || bytes.get(7) != Some(&b'-')
            || !(1..=12).contains(&month)
            || !(1..=31).contains(&day)
        {
            return None;
        }
        let mut millis = days_from_civil(year, month, day) * 86_400_000;
        if bytes.len() == 10 {
            return Some(Timestamp::from_millis(millis));
        }
        if !matches!(bytes.get(10), Some(b'T' | b't' | b' ')) {
            return None;
        }
        let (hour, minute) = (digits(bytes, 11, 2)?, digits(bytes, 14, 2)?);
        if bytes.get(13) != Some(&b':') || hour > 23 || minute > 59 {
            return None;
        }
        millis += hour * 3_600_000 + minute * 60_000;
        let mut at = 16;
        if bytes.get(at) == Some(&b':') {
            let second = digits(bytes, at + 1, 2)?;
            if second > 60 {
                return None;
            }
            millis += second * 1000;
            at += 3;
            if bytes.get(at) == Some(&b'.') {
                at += 1;
                let start = at;
                while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
                if at == start {
                    return None;
                }
                let mut frac = 0i64;
                for i in 0..3 {
                    frac = frac * 10
                        + bytes
                            .get(start + i)
                            .filter(|_| start + i < at)
                            .map_or(0, |b| i64::from(b - b'0'));
                }
                millis += frac;
            }
        }
        match bytes.get(at) {
            None => Some(Timestamp::from_millis(millis)),
            Some(b'Z' | b'z') if at + 1 == bytes.len() => Some(Timestamp::from_millis(millis)),
            Some(sign @ (b'+' | b'-')) if at + 6 == bytes.len() && bytes[at + 3] == b':' => {
                let offset =
                    digits(bytes, at + 1, 2)? * 3_600_000 + digits(bytes, at + 4, 2)? * 60_000;
                Some(Timestamp::from_millis(if *sign == b'+' {
                    millis - offset
                } else {
                    millis + offset
                }))
            }
            _ => None,
        }
    }

    /// Midnight UTC of its day: the first moment of the day it falls on. In
    /// a proof, of a symbolic time, a symbol too.
    #[must_use]
    pub fn start_of_day(self) -> Timestamp {
        let into_day = self.0 % DAY;
        Timestamp(if into_day < 0 { self.0 - into_day - DAY } else { self.0 - into_day })
    }

    /// The time in ISO 8601, UTC, to the millisecond.
    ///
    /// # Panics
    /// On a symbolic time, as [`millis`](Self::millis) does.
    #[must_use]
    #[track_caller]
    pub fn to_iso(self) -> String {
        iso(self.millis())
    }
}

fn iso(millis: i64) -> String {
    let days = millis.div_euclid(DAY);
    let rest = millis.rem_euclid(DAY);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// As a story writes it: its ISO 8601 text, quoted, which a
/// [`#[story]`](macro@crate::story::story) reads as the time (see
/// [`StrLiteral`](crate::story::StrLiteral)), so a value that holds one
/// prints as the code that makes it. A time outside the years
/// [`parse`](Timestamp::parse) reads is `Timestamp::from_millis(..)`.
impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let millis = self.formatted();
        if (FIRST..=LAST).contains(&millis) {
            write!(f, "{:?}", iso(millis))
        } else {
            write!(f, "Timestamp::from_millis({millis})")
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&iso(self.formatted()))
    }
}

impl Timestamp {
    /// The milliseconds, for `{:?}` or `{}`. Formatting reaches a value
    /// through `core::fmt`, which passes on no caller: what is not followed
    /// has no line of the domain's code to name.
    fn formatted(self) -> i64 {
        match self.0.known() {
            Known::Concrete(millis) => millis,
            Known::Symbolic(_) => {
                backend::unsupported("a symbolic Timestamp formatted ({:?} or {})", None)
            }
        }
    }
}

/// While a proof runs every `Timestamp` hashes alike, as an `Int` does.
impl Hash for Timestamp {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

impl PartialEq for Timestamp {
    #[track_caller]
    fn eq(&self, other: &Timestamp) -> bool {
        self.0 == other.0
    }
}
impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    #[track_caller]
    fn partial_cmp(&self, other: &Timestamp) -> Option<Ordering> {
        Some(self.cmp(other))
    }
    #[track_caller]
    fn lt(&self, other: &Timestamp) -> bool {
        self.0 < other.0
    }
    #[track_caller]
    fn le(&self, other: &Timestamp) -> bool {
        self.0 <= other.0
    }
    #[track_caller]
    fn gt(&self, other: &Timestamp) -> bool {
        self.0 > other.0
    }
    #[track_caller]
    fn ge(&self, other: &Timestamp) -> bool {
        self.0 >= other.0
    }
}

impl Ord for Timestamp {
    #[track_caller]
    fn cmp(&self, other: &Timestamp) -> Ordering {
        self.0.cmp(&other.0)
    }
}

/// The time `by` later. It panics where the milliseconds overflow an `i64`,
/// as an [`Int`] does, in release too: in a proof, the side of a symbolic
/// time on which it overflows dies.
impl Add<Duration> for Timestamp {
    type Output = Timestamp;
    #[track_caller]
    fn add(self, by: Duration) -> Timestamp {
        let Ok(by) = i64::try_from(by.as_millis()) else {
            panic!("a Timestamp plus {by:?} overflows")
        };
        Timestamp(self.0 + by)
    }
}

/// The time `by` earlier. It panics where the milliseconds overflow an
/// `i64`, as an [`Int`] does, in release too: in a proof, the side of a
/// symbolic time on which it overflows dies.
impl Sub<Duration> for Timestamp {
    type Output = Timestamp;
    #[track_caller]
    fn sub(self, by: Duration) -> Timestamp {
        let Ok(by) = i64::try_from(by.as_millis()) else {
            panic!("a Timestamp minus {by:?} overflows")
        };
        Timestamp(self.0 - by)
    }
}

/// Any time [`parse`](Timestamp::parse) reads, from year 0000 to 9999: a
/// time a counterexample prints is one a story can be given back.
impl Symbolic for Timestamp {
    fn fresh(name: &str) -> Self {
        let at = Timestamp(Int::fresh(name));
        assume(at.allowed());
        at
    }
    /// A state a command leaves with a time past year 9999 (or before year
    /// 0000) is one no proof starts from.
    fn allowed(&self) -> bool {
        Timestamp::from_millis(FIRST) <= *self && *self <= Timestamp::from_millis(LAST)
    }
}

/// A duration in milliseconds, as the clock counts them.
pub(crate) fn millis(by: Duration) -> i64 {
    i64::try_from(by.as_millis()).unwrap_or(i64::MAX)
}

/// A duration in a short form: `1d 2h`, `500ms`.
pub(crate) fn format_duration(by: Duration) -> String {
    let ms = by.as_millis();
    let parts = [
        (ms / 86_400_000, "d"),
        (ms / 3_600_000 % 24, "h"),
        (ms / 60_000 % 60, "m"),
        (ms / 1000 % 60, "s"),
        (ms % 1000, "ms"),
    ];
    let shown: Vec<String> =
        parts.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n}{unit}")).collect();
    if shown.is_empty() { "0ms".to_string() } else { shown.join(" ") }
}

impl crate::message::Message for Timestamp {
    fn tag(&self) -> &'static str {
        "Timestamp"
    }
    fn seal(&mut self, _: &mut crate::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

/// Where a story's [`clock`](crate::story::Story::clock) step moves the clock: a time, or text
/// that is not one, which fails the step saying so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClockAt {
    /// A time to move the clock to.
    At(Timestamp),
    /// Text that is not a time: the step fails saying so.
    Invalid(String),
}

impl ClockAt {
    /// An RFC 3339 time or a date, as [`Timestamp::parse`] reads them;
    /// anything else is [`ClockAt::Invalid`].
    #[must_use]
    pub fn parse(text: &str) -> ClockAt {
        Timestamp::parse(text).map_or_else(|| ClockAt::Invalid(text.to_string()), ClockAt::At)
    }

    /// The time it moves the clock to, or why it is none: `soon is not a time`.
    pub(crate) fn time(&self) -> Result<Timestamp, String> {
        match self {
            ClockAt::At(at) => Ok(*at),
            ClockAt::Invalid(text) => Err(format!("{text} is not a time")),
        }
    }

    /// The step, on one line: the time in ISO 8601, or what was given.
    pub(crate) fn describe(&self) -> String {
        match self {
            ClockAt::At(at) => at.to_iso(),
            ClockAt::Invalid(text) => text.clone(),
        }
    }
}

impl From<Timestamp> for ClockAt {
    fn from(at: Timestamp) -> ClockAt {
        ClockAt::At(at)
    }
}

impl From<&str> for ClockAt {
    fn from(text: &str) -> ClockAt {
        ClockAt::parse(text)
    }
}

impl From<String> for ClockAt {
    fn from(text: String) -> ClockAt {
        ClockAt::parse(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story::StrLiteral;

    #[test]
    fn a_time_is_allowed_from_year_0000_to_9999() {
        assert!(Timestamp::from_millis(FIRST).allowed());
        assert!(Timestamp::from_millis(LAST).allowed());
        assert!(!Timestamp::from_millis(FIRST - 1).allowed());
        assert!(!Timestamp::from_millis(LAST + 1).allowed());
    }

    #[test]
    fn parses_and_formats() {
        let t = Timestamp::parse("2026-01-01T00:00:00Z").unwrap();
        assert_eq!(t.millis(), 1_767_225_600_000);
        assert_eq!(t.to_iso(), "2026-01-01T00:00:00.000Z");
        // What a report prints of a time parses back to it.
        assert_eq!(Timestamp::parse(&t.to_iso()), Some(t));
        assert_eq!(
            Timestamp::parse("2026-01-02T09:00:00.250+01:00").unwrap().to_iso(),
            "2026-01-02T08:00:00.250Z"
        );
        assert_eq!(Timestamp::parse("2024-02-29").unwrap().to_iso(), "2024-02-29T00:00:00.000Z");
        assert_eq!(Timestamp::parse("tomorrow"), None);
        assert_eq!(format_duration(Duration::from_hours(25)), "1d 1h");
    }

    #[test]
    fn a_day_starts_at_midnight_utc_before_the_epoch_too() {
        let day = |text: &str| Timestamp::parse(text).unwrap().start_of_day().to_iso();
        assert_eq!(day("2026-10-09T09:00:00Z"), "2026-10-09T00:00:00.000Z");
        assert_eq!(day("2026-10-09T00:00:00Z"), "2026-10-09T00:00:00.000Z");
        assert_eq!(day("2026-10-09T23:59:59.999Z"), "2026-10-09T00:00:00.000Z");
        assert_eq!(day("1969-12-31T23:59:59.999Z"), "1969-12-31T00:00:00.000Z");
        assert_eq!(day("0000-01-01T12:00:00Z"), "0000-01-01T00:00:00.000Z");
    }

    #[test]
    fn a_time_prints_as_a_story_writes_it() {
        let t = Timestamp::parse("2026-01-01T00:00:00Z").unwrap();
        assert_eq!(format!("{t:?}"), "\"2026-01-01T00:00:00.000Z\"");
        assert_eq!(format!("{t}"), "2026-01-01T00:00:00.000Z");
        assert_eq!(<Timestamp as StrLiteral>::from_literal("2026-01-01T00:00:00.000Z"), t);
        let past = Timestamp::from_millis(LAST + 1);
        assert_eq!(format!("{past:?}"), format!("Timestamp::from_millis({})", LAST + 1));
    }

    #[test]
    #[should_panic(
        expected = "\"tomorrow\" is not a time: write it in RFC 3339, \"2026-01-02T09:00:00Z\", or as a date, \"2026-01-02\""
    )]
    fn a_literal_that_is_not_a_time_panics_naming_it() {
        let _ = <Timestamp as StrLiteral>::from_literal("tomorrow");
    }

    #[test]
    fn the_first_and_last_times_are_the_ones_parse_reads() {
        let first = Timestamp::from_millis(FIRST);
        let last = Timestamp::from_millis(LAST);
        assert_eq!(first.to_iso(), "0000-01-01T00:00:00.000Z");
        assert_eq!(last.to_iso(), "9999-12-31T23:59:59.999Z");
        assert_eq!(Timestamp::parse(&first.to_iso()), Some(first));
        assert_eq!(Timestamp::parse(&last.to_iso()), Some(last));
    }

    #[test]
    fn a_duration_moves_a_time_either_way() {
        let t = Timestamp::parse("2026-01-01T01:00:00Z").unwrap();
        let hour = Duration::from_hours(1);
        assert_eq!((t - hour).to_iso(), "2026-01-01T00:00:00.000Z");
        assert_eq!(t - hour + hour, t);
    }

    #[test]
    #[should_panic(expected = "Int subtraction overflowed")]
    fn a_time_before_the_first_millisecond_panics_in_release_too() {
        let _ = Timestamp::from_millis(i64::MIN) - Duration::from_millis(1);
    }

    #[test]
    #[should_panic(expected = "Int addition overflowed")]
    fn a_time_past_the_last_millisecond_panics_in_release_too() {
        let _ = Timestamp::from_millis(i64::MAX) + Duration::from_millis(1);
    }

    #[test]
    #[should_panic(expected = "a Timestamp minus 18446744073709551615.999999999s overflows")]
    fn subtracting_more_milliseconds_than_an_i64_holds_panics() {
        let _ = Timestamp::from_millis(0) - Duration::MAX;
    }

    #[test]
    #[should_panic(expected = "a Timestamp plus 18446744073709551615.999999999s overflows")]
    fn adding_more_milliseconds_than_an_i64_holds_panics() {
        let _ = Timestamp::from_millis(0) + Duration::MAX;
    }
}

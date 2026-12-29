use super::ParseTimestampError;
use std::fmt;
use std::ops::{Add, AddAssign, Sub, SubAssign};
use std::str::FromStr;
use std::time::Duration;

/// A moment, in milliseconds since the Unix epoch.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::Timestamp;
/// use alchemy_domain_test::time::ParseTimestampError;
/// use std::time::Duration;
///
/// let noon: Timestamp = "2024-03-01T12:00:00.000Z".parse()?;
/// let later = noon + Duration::from_secs(90 * 60);
/// assert_eq!(later.to_iso(), "2024-03-01T13:30:00.000Z");
/// assert!(noon < later);
/// let bad: Result<Timestamp, ParseTimestampError> = "soon".parse();
/// assert!(bad.is_err());
/// # Ok::<(), ParseTimestampError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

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

fn digits_slice(part: &[u8]) -> Option<i64> {
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(part).ok()?.parse().ok()
}

fn valid_month(month: i64) -> bool {
    (1..=12).contains(&month)
}

fn valid_day(day: i64) -> bool {
    (1..=31).contains(&day)
}

fn is_datetime_sep(b: u8) -> bool {
    matches!(b, b'T' | b't' | b' ')
}

fn valid_hm(hour: i64, minute: i64) -> bool {
    hour <= 23 && minute <= 59
}

fn parse_date(bytes: &[u8]) -> Option<(i64, &[u8])> {
    let [y0, y1, y2, y3, b'-', m0, m1, b'-', d0, d1, rest @ ..] = bytes else {
        return None;
    };
    let year = digits_slice(&[*y0, *y1, *y2, *y3])?;
    let month = digits_slice(&[*m0, *m1])?;
    let day = digits_slice(&[*d0, *d1])?;
    if !valid_month(month) || !valid_day(day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None;
    }
    Some((days * DAY, rest))
}

fn parse_hm(bytes: &[u8]) -> Option<(i64, &[u8])> {
    let [h0, h1, b':', m0, m1, rest @ ..] = bytes else {
        return None;
    };
    let hour = digits_slice(&[*h0, *h1])?;
    let minute = digits_slice(&[*m0, *m1])?;
    if !valid_hm(hour, minute) {
        return None;
    }
    Some((hour * 3_600_000 + minute * 60_000, rest))
}

fn parse_millis_fraction(frac_digits: &[u8]) -> i64 {
    let mut frac = 0i64;
    for i in 0..3 {
        frac = frac * 10 + frac_digits.get(i).map_or(0, |b| i64::from(b - b'0'));
    }
    frac
}

fn parse_seconds_and_fraction(bytes: &[u8]) -> Option<(i64, &[u8])> {
    let Some([b':', rest @ ..]) = bytes.get(..1).map(|_| bytes) else {
        return Some((0, bytes));
    };
    let [s0, s1, after_sec @ ..] = rest else {
        return None;
    };
    let second = digits_slice(&[*s0, *s1])?;
    if second > 60 {
        return None;
    }
    let mut millis = second * 1000;
    if let [b'.', after_dot @ ..] = after_sec {
        let count = after_dot.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 {
            return None;
        }
        let (frac_digits, tail) = after_dot.split_at(count);
        millis += parse_millis_fraction(frac_digits);
        return Some((millis, tail));
    }
    Some((millis, after_sec))
}

fn parse_tz_offset(bytes: &[u8]) -> Option<i64> {
    match bytes {
        [] | [b'Z' | b'z'] => Some(0),
        [sign @ (b'+' | b'-'), h0, h1, b':', m0, m1] => {
            let hour = digits_slice(&[*h0, *h1])?;
            let minute = digits_slice(&[*m0, *m1])?;
            if !valid_hm(hour, minute) {
                return None;
            }
            let offset = hour * 3_600_000 + minute * 60_000;
            Some(if *sign == b'+' { -offset } else { offset })
        }
        _ => None,
    }
}

impl Timestamp {
    /// The first moment [`Timestamp::parse`] reads: `0000-01-01T00:00:00.000Z`.
    pub const MIN: Timestamp = Timestamp(FIRST);

    /// The last moment [`Timestamp::parse`] reads: `9999-12-31T23:59:59.999Z`.
    pub const MAX: Timestamp = Timestamp(LAST);

    /// The moment `millis` milliseconds after the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Timestamp {
        Timestamp(millis)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn millis(self) -> i64 {
        self.0
    }

    /// Parse an RFC 3339 time (`2026-01-02T09:00:00Z`, with optional seconds,
    /// fraction and offset) or a date (`2026-01-02`, midnight UTC).
    #[must_use]
    pub fn parse(text: &str) -> Option<Timestamp> {
        let (day_millis, rest) = parse_date(text.trim().as_bytes())?;
        if rest.is_empty() {
            return Some(Timestamp::from_millis(day_millis));
        }
        let [sep, after_sep @ ..] = rest else {
            return None;
        };
        if !is_datetime_sep(*sep) {
            return None;
        }
        let (hm_millis, rest) = parse_hm(after_sep)?;
        let (sec_millis, rest) = parse_seconds_and_fraction(rest)?;
        let offset = parse_tz_offset(rest)?;
        Some(Timestamp::from_millis(day_millis + hm_millis + sec_millis + offset))
    }

    /// Midnight UTC of its day: the first moment of the day it falls on.
    #[must_use]
    pub const fn start_of_day(self) -> Timestamp {
        let into_day = self.0 % DAY;
        Timestamp(if into_day < 0 {
            (self.0 - into_day).saturating_sub(DAY)
        } else {
            self.0 - into_day
        })
    }

    /// The time in ISO 8601, UTC, to the millisecond.
    #[must_use]
    pub fn to_iso(self) -> String {
        self.to_string()
    }

    /// The moment `by` later, or `None` if adding overflows `i64` milliseconds.
    #[must_use]
    pub fn checked_add(self, by: Duration) -> Option<Timestamp> {
        let by = i64::try_from(by.as_millis()).ok()?;
        self.0.checked_add(by).map(Timestamp)
    }

    /// The moment `by` earlier, or `None` if subtracting overflows `i64` milliseconds.
    #[must_use]
    pub fn checked_sub(self, by: Duration) -> Option<Timestamp> {
        let by = i64::try_from(by.as_millis()).ok()?;
        self.0.checked_sub(by).map(Timestamp)
    }

    /// The moment `by` later: held at the last millisecond rather than past it.
    pub(crate) fn saturating_add(self, by: Duration) -> Timestamp {
        Timestamp(self.0.saturating_add(millis(by)))
    }

    /// The duration elapsed since `earlier`, saturating at zero if `self < earlier`.
    #[must_use]
    pub fn duration_since(self, earlier: Timestamp) -> Duration {
        if self.0 <= earlier.0 {
            Duration::ZERO
        } else {
            Duration::from_millis(self.0.abs_diff(earlier.0))
        }
    }
}

fn fmt_iso(millis: i64, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let days = millis.div_euclid(DAY);
    let rest = millis.rem_euclid(DAY);
    let (y, m, d) = civil_from_days(days);
    write!(
        f,
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// As a story writes it: its ISO 8601 text, quoted, which a
/// [`#[story]`](macro@crate::story) reads as the time (see
/// [`Literal`](crate::story::Literal)), so a value that holds one
/// prints as the code that makes it. A time outside the years
/// [`parse`](Timestamp::parse) reads is `Timestamp::from_millis(..)`.
impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if (FIRST..=LAST).contains(&self.0) {
            f.write_str("\"")?;
            fmt_iso(self.0, f)?;
            f.write_str("\"")
        } else {
            write!(f, "Timestamp::from_millis({})", self.0)
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_iso(self.0, f)
    }
}

impl FromStr for Timestamp {
    type Err = ParseTimestampError;

    fn from_str(text: &str) -> Result<Timestamp, ParseTimestampError> {
        Timestamp::parse(text).ok_or_else(|| ParseTimestampError::new(text))
    }
}

/// The time `by` later. Panics if the milliseconds overflow an `i64`.
impl Add<Duration> for Timestamp {
    type Output = Timestamp;
    #[track_caller]
    fn add(self, by: Duration) -> Timestamp {
        let Ok(by) = i64::try_from(by.as_millis()) else {
            panic!("a Timestamp plus {by:?} overflows")
        };
        let Some(sum) = self.0.checked_add(by) else { panic!("a Timestamp plus {by:?} overflows") };
        Timestamp(sum)
    }
}

/// Advance this timestamp by `by`. Panics if the milliseconds overflow an `i64`.
impl AddAssign<Duration> for Timestamp {
    #[track_caller]
    fn add_assign(&mut self, by: Duration) {
        *self = *self + by;
    }
}

/// The time `by` earlier. Panics if the milliseconds overflow an `i64`.
impl Sub<Duration> for Timestamp {
    type Output = Timestamp;
    #[track_caller]
    fn sub(self, by: Duration) -> Timestamp {
        let Ok(by) = i64::try_from(by.as_millis()) else {
            panic!("a Timestamp minus {by:?} overflows")
        };
        let Some(diff) = self.0.checked_sub(by) else {
            panic!("a Timestamp minus {by:?} overflows")
        };
        Timestamp(diff)
    }
}

/// Rewind this timestamp by `by`. Panics if the milliseconds overflow an `i64`.
impl SubAssign<Duration> for Timestamp {
    #[track_caller]
    fn sub_assign(&mut self, by: Duration) {
        *self = *self - by;
    }
}

fn millis(by: Duration) -> i64 {
    i64::try_from(by.as_millis()).unwrap_or(i64::MAX)
}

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

impl crate::Message for Timestamp {
    fn tag(&self) -> &'static str {
        "Timestamp"
    }
    fn seal(&mut self, _: &mut crate::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

#[cfg(feature = "serde")]
mod serde;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story::Literal;

    #[test]
    fn min_and_max_match_parse_bounds() {
        assert_eq!(Timestamp::MIN, Timestamp::from_millis(FIRST));
        assert_eq!(Timestamp::MAX, Timestamp::from_millis(LAST));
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
        assert_eq!(<Timestamp as Literal<_>>::from_literal("2026-01-01T00:00:00.000Z"), t);
        let past = Timestamp::from_millis(LAST + 1);
        assert_eq!(format!("{past:?}"), format!("Timestamp::from_millis({})", LAST + 1));
    }

    #[test]
    #[should_panic(
        expected = "\"tomorrow\" is not a time: write it in RFC 3339, \"2026-01-02T09:00:00Z\", or as a date, \"2026-01-02\""
    )]
    fn a_literal_that_is_not_a_time_panics_naming_it() {
        let _ = <Timestamp as Literal<_>>::from_literal("tomorrow");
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
    #[should_panic(expected = "a Timestamp minus 1 overflows")]
    fn a_time_before_the_first_millisecond_panics_in_release_too() {
        let _ = Timestamp::from_millis(i64::MIN) - Duration::from_millis(1);
    }

    #[test]
    #[should_panic(expected = "a Timestamp plus 1 overflows")]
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

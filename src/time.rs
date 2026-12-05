//! Time as a story sees it: epoch milliseconds on a clock the story moves.

use std::fmt;
use std::time::Duration;

/// A moment, in milliseconds since the Unix epoch.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub i64);

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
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
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

fn digits(s: &[u8], from: usize, len: usize) -> Option<i64> {
    let part = s.get(from..from + len)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(part).ok()?.parse().ok()
}

impl Timestamp {
    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub fn millis(self) -> i64 {
        self.0
    }

    #[allow(clippy::many_single_char_names)] // y, m, d, h and s are the names of a date's parts
    /// Parse an RFC 3339 time (`2026-01-02T09:00:00Z`, with optional seconds,
    /// fraction and offset) or a date (`2026-01-02`, midnight UTC).
    pub fn parse(text: &str) -> Option<Timestamp> {
        let s = text.trim().as_bytes();
        let (y, m, d) = (digits(s, 0, 4)?, digits(s, 5, 2)?, digits(s, 8, 2)?);
        if s.get(4) != Some(&b'-')
            || s.get(7) != Some(&b'-')
            || !(1..=12).contains(&m)
            || !(1..=31).contains(&d)
        {
            return None;
        }
        let mut millis = days_from_civil(y, m, d) * 86_400_000;
        if s.len() == 10 {
            return Some(Timestamp(millis));
        }
        if !matches!(s.get(10), Some(b'T' | b't' | b' ')) {
            return None;
        }
        let (h, min) = (digits(s, 11, 2)?, digits(s, 14, 2)?);
        if s.get(13) != Some(&b':') || h > 23 || min > 59 {
            return None;
        }
        millis += h * 3_600_000 + min * 60_000;
        let mut at = 16;
        if s.get(at) == Some(&b':') {
            let sec = digits(s, at + 1, 2)?;
            if sec > 60 {
                return None;
            }
            millis += sec * 1000;
            at += 3;
            if s.get(at) == Some(&b'.') {
                at += 1;
                let start = at;
                while s.get(at).is_some_and(u8::is_ascii_digit) {
                    at += 1;
                }
                if at == start {
                    return None;
                }
                let mut frac = 0i64;
                for i in 0..3 {
                    frac = frac * 10
                        + s.get(start + i)
                            .filter(|_| start + i < at)
                            .map_or(0, |b| i64::from(b - b'0'));
                }
                millis += frac;
            }
        }
        match s.get(at) {
            None => Some(Timestamp(millis)),
            Some(b'Z' | b'z') if at + 1 == s.len() => Some(Timestamp(millis)),
            Some(sign @ (b'+' | b'-')) if at + 6 == s.len() && s[at + 3] == b':' => {
                let offset = digits(s, at + 1, 2)? * 3_600_000 + digits(s, at + 4, 2)? * 60_000;
                Some(Timestamp(if *sign == b'+' {
                    millis - offset
                } else {
                    millis + offset
                }))
            }
            _ => None,
        }
    }

    /// The time in ISO 8601, UTC, to the millisecond.
    #[must_use]
    pub fn to_iso(self) -> String {
        let days = self.0.div_euclid(86_400_000);
        let rest = self.0.rem_euclid(86_400_000);
        let (y, m, d) = civil_from_days(days);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
            rest / 3_600_000,
            rest / 60_000 % 60,
            rest / 1000 % 60,
            rest % 1000
        )
    }
}

/// As the time it is, so a message that holds one reads in a failure.
impl fmt::Debug for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_iso())
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_iso())
    }
}

impl std::ops::Add<Duration> for Timestamp {
    type Output = Timestamp;
    fn add(self, by: Duration) -> Timestamp {
        Timestamp(self.0.saturating_add(millis(by)))
    }
}

/// A duration in milliseconds, as the clock counts them.
pub(crate) fn millis(by: Duration) -> i64 {
    i64::try_from(by.as_millis()).unwrap_or(i64::MAX)
}

/// Where a `clock` step moves the clock to.
#[derive(Clone, Debug)]
pub enum ClockAt {
    At(Timestamp),
    /// A string that is not a time: the step fails saying so.
    Invalid(String),
}

impl From<Timestamp> for ClockAt {
    fn from(at: Timestamp) -> Self {
        ClockAt::At(at)
    }
}
impl From<i64> for ClockAt {
    fn from(millis: i64) -> Self {
        ClockAt::At(Timestamp(millis))
    }
}
impl From<&str> for ClockAt {
    fn from(text: &str) -> Self {
        Timestamp::parse(text).map_or_else(|| ClockAt::Invalid(text.to_string()), ClockAt::At)
    }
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
    let shown: Vec<String> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if shown.is_empty() {
        "0ms".to_string()
    } else {
        shown.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        let t = Timestamp::parse("2026-01-01T00:00:00Z").unwrap();
        assert_eq!(t.0, 1_767_225_600_000);
        assert_eq!(t.to_iso(), "2026-01-01T00:00:00.000Z");
        assert_eq!(
            Timestamp::parse("2026-01-02T09:00:00.250+01:00")
                .unwrap()
                .to_iso(),
            "2026-01-02T08:00:00.250Z"
        );
        assert_eq!(
            Timestamp::parse("2024-02-29").unwrap().to_iso(),
            "2024-02-29T00:00:00.000Z"
        );
        assert_eq!(Timestamp::parse("tomorrow"), None);
        assert_eq!(format_duration(Duration::from_hours(25)), "1d 1h");
    }
}

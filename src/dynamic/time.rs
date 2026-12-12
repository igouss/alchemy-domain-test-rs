//! Time as a story written at run time gives it: a point the clock moves to,
//! or a stretch it moves forward by, either of which may not be one.

use crate::time::{Timestamp, format_duration};
use std::time::Duration;

/// Where a [`clock`](super::DynStory::clock) step moves the clock: a time,
/// or text that is not one, which fails the step saying so. A story gives a
/// [`Timestamp`] or text, which it reads as [`ClockAt::parse`] does.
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

/// How far an [`advance`](super::DynStory::advance) step moves the clock:
/// forward by a duration, or what it cannot move by (back, or something that
/// is not a duration), which fails the step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Advance {
    /// Forward by this long.
    By(Duration),
    /// Back by this long: the clock only moves forward, so the step fails.
    Back(Duration),
    /// Text that is not a duration: the step fails saying so.
    Invalid(String),
}

impl Advance {
    /// A signed number of milliseconds: back when negative.
    #[must_use]
    pub fn millis(millis: i64) -> Advance {
        let by = Duration::from_millis(millis.unsigned_abs());
        if millis < 0 { Advance::Back(by) } else { Advance::By(by) }
    }

    /// How far it moves the clock forward, or why it cannot: the clock
    /// only moves forward, by a duration.
    pub(crate) fn forward(&self) -> Result<Duration, String> {
        match self {
            Advance::By(by) => Ok(*by),
            Advance::Back(_) => {
                Err(format!("the clock only moves forward, not by {}", self.describe()))
            }
            Advance::Invalid(text) => Err(format!("{text} is not a duration")),
        }
    }

    /// The step, on one line: `+1h`, `-1h`, or what was given.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Advance::By(by) => format!("+{}", format_duration(*by)),
            Advance::Back(by) => format!("-{}", format_duration(*by)),
            Advance::Invalid(text) => text.clone(),
        }
    }
}

impl From<Duration> for Advance {
    fn from(by: Duration) -> Advance {
        Advance::By(by)
    }
}

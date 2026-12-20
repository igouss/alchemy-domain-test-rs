//! Time: epoch milliseconds ([`Timestamp`]), on a clock a story moves.

pub(crate) mod timestamp;

pub(crate) use timestamp::format_duration;

use crate::Timestamp;
use std::fmt;

/// The error returned when parsing a [`Timestamp`] via [`FromStr`](std::str::FromStr) fails.
/// See [`Timestamp`'s example](crate::Timestamp#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseTimestampError {
    input: String,
}

impl ParseTimestampError {
    pub(crate) fn new(input: impl Into<String>) -> ParseTimestampError {
        ParseTimestampError { input: input.into() }
    }

    /// The text that could not be parsed as a [`Timestamp`].
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl fmt::Display for ParseTimestampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is not a time", self.input)
    }
}

impl std::error::Error for ParseTimestampError {}

/// Where a story's [`clock`](crate::Story::clock) step moves the clock: a time, or text
/// that is not one, which fails the step saying so.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// use alchemy_domain_test::time::ClockAt;
///
/// assert_eq!(Some(ClockAt::parse("2026-01-01")), Timestamp::parse("2026-01-01").map(ClockAt::At));
/// assert_eq!(ClockAt::parse("soon"), ClockAt::Invalid("soon".to_string()));
/// ```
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

    pub(crate) fn time(&self) -> Result<Timestamp, NotATime<'_>> {
        match self {
            ClockAt::At(at) => Ok(*at),
            ClockAt::Invalid(text) => Err(NotATime(text)),
        }
    }

    pub(crate) fn describe(&self) -> String {
        match self {
            ClockAt::At(at) => at.to_iso(),
            ClockAt::Invalid(text) => text.clone(),
        }
    }
}

/// The text a clock was to be moved to, which is not a time.
pub(crate) struct NotATime<'a>(&'a str);

impl fmt::Display for NotATime<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is not a time", self.0)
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
        Timestamp::parse(&text).map_or(ClockAt::Invalid(text), ClockAt::At)
    }
}

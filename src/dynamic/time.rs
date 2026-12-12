//! Time as a story written at run time gives it: a stretch the clock moves
//! forward by, which may not be one.

use crate::time::format_duration;
use std::time::Duration;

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

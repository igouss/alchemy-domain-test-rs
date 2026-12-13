//! Time as a story written at run time gives it: a stretch the clock moves
//! forward by, which may not be one.

use crate::time::format_duration;
use std::time::Duration;

/// How far an `advance` step moves the clock: forward by a duration; or not
/// at all (back, or by something that is not a duration), which fails the
/// step: the step as it shows, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Advance(pub(super) Result<Duration, (String, String)>);

impl Advance {
    /// How far it moves the clock forward, or why it cannot: the clock
    /// only moves forward, by a duration.
    pub(crate) fn forward(&self) -> Result<Duration, String> {
        self.0.clone().map_err(|(_, why)| why)
    }

    /// The duration it moves the clock forward by, as a typed story's does.
    pub(crate) fn by(&self) -> Option<Duration> {
        self.0.as_ref().ok().copied()
    }

    /// The step, on one line: `+1h`, `-1h`, or what was given.
    pub(crate) fn describe(&self) -> String {
        match &self.0 {
            Ok(by) => format!("+{}", format_duration(*by)),
            Err((shown, _)) => shown.clone(),
        }
    }
}

impl From<Duration> for Advance {
    fn from(by: Duration) -> Advance {
        Advance(Ok(by))
    }
}

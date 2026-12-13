//! Time as a story written at run time gives it: a stretch the clock moves
//! forward by, which may not be one.

use crate::time::format_duration;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

/// How far an `advance` step moves the clock: forward by a duration; or not
/// at all, which fails the step.
#[derive(Clone)]
pub(crate) struct Advance(pub(super) Result<Duration, Rc<dyn NotForward>>);

/// An advance that does not move the clock forward (the JavaScript binding's, back or by what
/// is not a duration): its `Display` says why.
pub(crate) trait NotForward: fmt::Display {
    /// The step, on one line: `-1h`, or what was given.
    fn shown(&self) -> String;
}

impl Advance {
    /// How far it moves the clock forward, or why it cannot: the clock
    /// only moves forward, by a duration.
    pub(crate) fn forward(&self) -> Result<Duration, &dyn NotForward> {
        self.0.as_ref().copied().map_err(|not_forward| &**not_forward)
    }

    /// The duration it moves the clock forward by, as a typed story's does.
    pub(crate) fn by(&self) -> Option<Duration> {
        self.0.as_ref().ok().copied()
    }

    /// The step, on one line: `+1h`, or how one that does not move forward shows.
    pub(crate) fn describe(&self) -> String {
        match &self.0 {
            Ok(by) => format!("+{}", format_duration(*by)),
            Err(not_forward) => not_forward.shown(),
        }
    }
}

impl From<Duration> for Advance {
    fn from(by: Duration) -> Advance {
        Advance(Ok(by))
    }
}

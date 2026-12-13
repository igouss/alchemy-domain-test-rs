//! An advance as the JavaScript binding gives it: signed milliseconds, or what is not a duration.

use crate::dynamic::Advance;
use crate::dynamic::time::NotForward;
use crate::time::format_duration;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

impl Advance {
    /// A signed number of milliseconds: back when negative, which fails the step.
    pub(crate) fn millis(millis: i64) -> Advance {
        let by = Duration::from_millis(millis.unsigned_abs());
        Advance(if millis < 0 { Err(Rc::new(Unmoved::Back(by))) } else { Ok(by) })
    }

    /// Text that is not a duration: the step fails saying so.
    pub(crate) fn invalid(text: String) -> Advance {
        Advance(Err(Rc::new(Unmoved::NotADuration(text))))
    }
}

/// How the binding's advance does not move the clock forward.
enum Unmoved {
    Back(Duration),
    NotADuration(String),
}

impl NotForward for Unmoved {
    fn shown(&self) -> String {
        match self {
            Unmoved::Back(by) => format!("-{}", format_duration(*by)),
            Unmoved::NotADuration(text) => text.clone(),
        }
    }
}

impl fmt::Display for Unmoved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unmoved::Back(_) => write!(f, "the clock only moves forward, not by {}", self.shown()),
            Unmoved::NotADuration(text) => write!(f, "{text} is not a duration"),
        }
    }
}

//! An advance as the JavaScript binding gives it: signed milliseconds, or what is not a duration.

use crate::dynamic::Advance;
use crate::time::format_duration;
use std::time::Duration;

impl Advance {
    /// A signed number of milliseconds: back when negative, which fails the step.
    pub(crate) fn millis(millis: i64) -> Advance {
        let by = Duration::from_millis(millis.unsigned_abs());
        if millis < 0 {
            let shown = format!("-{}", format_duration(by));
            let why = format!("the clock only moves forward, not by {shown}");
            Advance(Err((shown, why)))
        } else {
            Advance(Ok(by))
        }
    }

    /// Text that is not a duration: the step fails saying so.
    pub(crate) fn invalid(text: String) -> Advance {
        let why = format!("{text} is not a duration");
        Advance(Err((text, why)))
    }
}

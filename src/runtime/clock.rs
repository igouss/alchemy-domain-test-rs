//! A moment on a run's clock.

use crate::Timestamp;
use crate::time::millis;
use std::time::Duration;

/// A moment on a run's clock, in milliseconds since the Unix epoch. The
/// run's time is always known: only what user code is given of it is a
/// [`Timestamp`], which a proof may make a symbol.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct Moment(i64);

impl Moment {
    pub(crate) const fn from_millis(millis: i64) -> Moment {
        Moment(millis)
    }

    /// The moment `at` names.
    ///
    /// # Panics
    /// On a symbolic `at`, as [`Timestamp::millis`] does.
    #[track_caller]
    pub(crate) fn of(at: Timestamp) -> Moment {
        Moment(at.millis())
    }

    /// The moment `by` later: held at the last millisecond rather than past it.
    pub(crate) fn saturating_add(self, by: Duration) -> Moment {
        Moment(self.0.saturating_add(millis(by)))
    }

    /// The time from `earlier` to this one: none when `earlier` is the
    /// later, as with std's `Instant::duration_since`.
    pub(crate) fn duration_since(self, earlier: Moment) -> Duration {
        Duration::from_millis(u64::try_from(self.0.saturating_sub(earlier.0)).unwrap_or(0))
    }
}

impl From<Moment> for Timestamp {
    fn from(moment: Moment) -> Timestamp {
        Timestamp::from_millis(moment.0)
    }
}

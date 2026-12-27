use crate::Timestamp;
use crate::block::StreamRef;
use std::fmt;
use std::time::Duration;

/// When a scheduled command is due, and optionally the id it is scheduled
/// under. A `Timestamp` or a `Duration` converts. See [the module's example](crate::effects#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub(crate) when: When,
    pub(crate) id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum When {
    At(Timestamp),
    After(Duration),
}

impl Due {
    /// When the clock reaches `at`.
    #[must_use]
    pub fn at(at: Timestamp) -> Due {
        Due { when: When::At(at), id: None }
    }
    /// Once `after` has passed on the clock.
    #[must_use]
    pub fn after(after: Duration) -> Due {
        Due { when: When::After(after), id: None }
    }
    /// Under this id on its instance, to replace or unschedule it by: `stall:t-1`.
    #[must_use]
    pub fn id(self, id: impl Into<String>) -> Due {
        Due { id: Some(id.into()), ..self }
    }
}

impl From<Timestamp> for Due {
    fn from(at: Timestamp) -> Due {
        Due::at(at)
    }
}

impl From<Duration> for Due {
    fn from(after: Duration) -> Due {
        Due::after(after)
    }
}

/// What scheduling a command returns (upstream's `ScheduleReceipt`).
/// See [the module's example](crate::effects#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleReceipt {
    /// The id given in [`Due::id`], or the one derived for the command.
    pub command_id: String,
    /// When the command is due: the time it is sent at.
    pub at: Timestamp,
}

/// Why unscheduling a command cancelled nothing (upstream's `AlreadyExecuted`,
/// `AlreadyCancelled` and `NotScheduled`, Aggregate.ts). See [the module's
/// example](crate::effects#examples) of a schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum UnscheduleError {
    /// The command ran first: a deadline that fired before it was cancelled.
    AlreadyExecuted {
        /// The instance's stream.
        stream: StreamRef,
        /// The id it was scheduled under.
        command_id: String,
    },
    /// The command was cancelled already.
    AlreadyCancelled {
        /// The instance's stream.
        stream: StreamRef,
        /// The id it was scheduled under.
        command_id: String,
    },
    /// Nothing was ever scheduled under the id on the instance.
    NotScheduled {
        /// The instance's stream.
        stream: StreamRef,
        /// The id named.
        command_id: String,
    },
}

impl UnscheduleError {
    /// Upstream's tag, the variant's name.
    pub(crate) fn tag(&self) -> &'static str {
        match self {
            UnscheduleError::AlreadyExecuted { .. } => "AlreadyExecuted",
            UnscheduleError::AlreadyCancelled { .. } => "AlreadyCancelled",
            UnscheduleError::NotScheduled { .. } => "NotScheduled",
        }
    }

    pub(crate) fn named(&self) -> (&StreamRef, &str) {
        match self {
            UnscheduleError::AlreadyExecuted { stream, command_id }
            | UnscheduleError::AlreadyCancelled { stream, command_id }
            | UnscheduleError::NotScheduled { stream, command_id } => (stream, command_id),
        }
    }
}

impl fmt::Display for UnscheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            UnscheduleError::AlreadyExecuted { .. } => "already ran",
            UnscheduleError::AlreadyCancelled { .. } => "was already cancelled",
            UnscheduleError::NotScheduled { .. } => "was never scheduled",
        };
        let (stream, command_id) = self.named();
        write!(f, "{}: the command under {command_id} on {stream} {what}", self.tag())
    }
}

impl std::error::Error for UnscheduleError {}

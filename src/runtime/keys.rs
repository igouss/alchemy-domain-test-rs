//! What the runtime keeps its runs, signals and schedules by.

use crate::dynamic::{Name, StreamRef};
use std::fmt;

/// One run of a saga: the saga, and the key it runs under.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct RunKey {
    pub saga: Name,
    pub key: String,
}

impl RunKey {
    pub fn new(saga: impl Into<Name>, key: impl Into<String>) -> RunKey {
        RunKey {
            saga: saga.into(),
            key: key.into(),
        }
    }
}

/// `Saga/key`, as a task's label and a run's defect name it.
impl fmt::Display for RunKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.saga, self.key)
    }
}

/// A signal of one saga run, by its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SignalKey {
    pub run: RunKey,
    pub signal: Name,
}

/// A command scheduled on an aggregate instance's stream, by the id it is
/// scheduled under.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ScheduleKey {
    pub stream: StreamRef,
    pub id: String,
}

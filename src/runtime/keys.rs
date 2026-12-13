use crate::block::{Name, StreamRef};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct RunKey {
    pub saga: Name,
    pub key: String,
}

impl RunKey {
    pub(crate) fn new(saga: impl Into<Name>, key: impl Into<String>) -> RunKey {
        RunKey { saga: saga.into(), key: key.into() }
    }
}

/// `Saga/key`, as a task's label and a run's defect name it.
impl fmt::Display for RunKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.saga, self.key)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SignalKey {
    pub run: RunKey,
    pub signal: Name,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ScheduleKey {
    pub stream: StreamRef,
    pub id: String,
}

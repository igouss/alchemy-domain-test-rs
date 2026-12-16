//! What a unit of work reads and writes, and when two units conflict: the
//! relation that decides which orders of concurrent work a story explores.
//!
//! A unit is one turn of a task: a policy's reaction, a step of a saga run,
//! or a scheduled command firing. It reads
//! - the instance a command it sends is decided on (whether it is accepted or
//!   refused), and each instance a decision reads;
//! - what it asks for through `Effects`: an instance's state, a view key, a
//!   stream key's entries, a saga run's status or result;
//! - a signal its saga run waits for, and a subject's key it opens a sealed
//!   value with;
//!
//! and writes
//! - each stream it commits to, and the view keys and stream keys those
//!   commits reach through views and projections;
//! - each instance it rewrites or compacts, and what that rebuilds;
//! - a saga run it starts or ends, and a schedule it arms, cancels or fires;
//! - a signal it completes, and a subject's key it shreds.
//!
//! Two units conflict when one writes what the other reads or writes. Units
//! that do not conflict commute, so one order of them covers both; a story
//! also tries first each unit that conflicts with one let ahead of it.
//!
//! Upstream counts only the streams a unit committed to (InMemory.ts,
//! `drainManual`), so a story here explores every order upstream does and
//! more: a command refused in one order and accepted in another, and a unit
//! that reads what another writes.

use super::{RunKey, ScheduleKey, SignalKey, Unit};
use crate::block::{Name, StreamRef};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Resource {
    /// An aggregate instance's stream (`Account/a-1`), or a view key
    /// (`AccountSummary/a-1`): its state and the events it emits.
    Stream(StreamRef),
    /// A key of a stream the projections write (`AccountCard/a-1`).
    Entries {
        stream: Name,
        key: Rc<str>,
    },
    /// A saga run: whether it runs, and how it ended.
    Run(RunKey),
    Schedule(ScheduleKey),
    Signal(SignalKey),
    /// A subject's key in the story's vault: shredded, or opened with.
    Subject(Rc<str>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Access {
    tracking: bool,
    reads: Vec<Resource>,
    writes: Vec<Resource>,
}

impl Access {
    pub(crate) fn tracking(enabled: bool) -> Access {
        Access { tracking: enabled, reads: Vec::new(), writes: Vec::new() }
    }

    pub(crate) fn read(&mut self, resource: Resource) {
        if self.tracking && !self.reads.contains(&resource) {
            self.reads.push(resource);
        }
    }

    pub(crate) fn read_with(&mut self, make: impl FnOnce() -> Resource) {
        if self.tracking {
            self.read(make());
        }
    }

    pub(crate) fn write(&mut self, resource: Resource) {
        if self.tracking && !self.writes.contains(&resource) {
            self.writes.push(resource);
        }
    }

    pub(crate) fn write_with(&mut self, make: impl FnOnce() -> Resource) {
        if self.tracking {
            self.write(make());
        }
    }

    /// Add what `more` read and wrote: a unit polled again goes on.
    pub(crate) fn join(&mut self, more: Access) {
        if !more.reads.is_empty() || !more.writes.is_empty() {
            self.tracking = true;
        }
        for resource in more.reads {
            self.read(resource);
        }
        for resource in more.writes {
            self.write(resource);
        }
    }

    /// Whether it wrote events: committed, rewrote or compacted them.
    pub(crate) fn writes_events(&self) -> bool {
        self.writes.iter().any(|resource| matches!(resource, Resource::Stream(_)))
    }

    pub(crate) fn conflicts(&self, other: &Access) -> bool {
        let meets = |writes: &[Resource], touched: &Access| {
            writes.iter().any(|resource| {
                touched.writes.contains(resource) || touched.reads.contains(resource)
            })
        };
        meets(&self.writes, other) || meets(&other.writes, self)
    }
}

/// What each unit of a run read and wrote, as it ran.
#[derive(Default)]
pub(crate) struct Accesses(HashMap<Unit, Access>);

impl Accesses {
    pub(crate) fn ran(&mut self, unit: &Unit, access: Access) {
        self.0.entry(unit.clone()).or_default().join(access);
    }

    /// Whether `a` and `b` both ran, and conflict.
    pub(crate) fn conflict(&self, a: &Unit, b: &Unit) -> bool {
        self.0.get(a).zip(self.0.get(b)).is_some_and(|(a, b)| a.conflicts(b))
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, Resource};
    use crate::block::StreamRef;

    fn stream(name: &'static str) -> Resource {
        Resource::Stream(StreamRef::aggregate(name, "1"))
    }

    fn access(reads: &[&'static str], writes: &[&'static str]) -> Access {
        let mut access = Access::tracking(true);
        for name in reads {
            access.read(stream(name));
        }
        for name in writes {
            access.write(stream(name));
        }
        access
    }

    #[test]
    fn units_conflict_when_one_writes_what_the_other_touches() {
        let writes_a = access(&[], &["A"]);
        assert!(writes_a.conflicts(&access(&[], &["A"])));
        assert!(writes_a.conflicts(&access(&["A"], &[])));
        assert!(access(&["A"], &[]).conflicts(&writes_a));
        assert!(!access(&["A"], &[]).conflicts(&access(&["A"], &[])));
        assert!(!writes_a.conflicts(&access(&["B"], &["B"])));
    }

    #[test]
    fn what_shares_a_name_is_still_two_things() {
        let instance = Resource::Stream(StreamRef::aggregate("Account", "1"));
        let view_key = Resource::Stream(StreamRef::view("Account", "1"));
        let entries = Resource::Entries { stream: "Account".into(), key: "1".into() };
        let writes = |resource: &Resource| {
            let mut access = Access::tracking(true);
            access.write(resource.clone());
            access
        };
        assert!(!writes(&instance).conflicts(&writes(&view_key)));
        assert!(!writes(&instance).conflicts(&writes(&entries)));
        assert!(!writes(&view_key).conflicts(&writes(&entries)));
    }

    #[test]
    fn a_unit_polled_again_adds_what_it_touched() {
        let mut unit = access(&["A"], &[]);
        unit.join(access(&[], &["B"]));
        assert_eq!(unit, access(&["A"], &["B"]));
    }
}

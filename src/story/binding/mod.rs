//! What only the JavaScript binding asks of a story: the steps of a story by name, which name
//! the blocks of a model defined at run time and hold erased values, and a sent command as the
//! runtime holds it.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;
#[cfg(test)]
mod tests;

pub(crate) use environment::Service;

use super::{Check, Checking, Sending, Sent, StreamId};
use crate::block::{Name, StreamRef};
use crate::dynamic::{Key, Val};
use std::rc::Rc;

impl Sent<'_> {
    /// The command, as the runtime holds it.
    #[must_use]
    pub(crate) fn value(&self) -> &Val {
        self.payload
    }
}

impl StreamId {
    /// An instance of an aggregate of a model defined at run time: the
    /// stream's name names the aggregate.
    pub(in crate::story) fn named(stream: &StreamRef) -> StreamId {
        StreamId { key: Key::named(stream.origin().name().clone()), stream: stream.clone() }
    }
}

impl Sending {
    /// A command of a model defined at run time: its tag names it, as
    /// upstream names a command by its `_tag`.
    pub(crate) fn named(command: Val) -> Sending {
        Sending { key: Key::named(Name::new(command.tag())), command }
    }
}

impl Check {
    /// The value passes `matches`, a pattern the report shows as the
    /// dialect writes `shown`.
    #[must_use]
    pub(crate) fn matching(shown: Val, matches: impl Fn(&Val) -> bool + 'static) -> Check {
        Check(Checking::Matches { expected: Rc::new(shown), matches: Rc::new(matches) })
    }

    /// The value equals `expected`: of its type, and `==`.
    #[must_use]
    pub(crate) fn equals(expected: Val) -> Check {
        Check::matching(expected.clone(), move |actual| *actual == expected)
    }

    /// The value passes `holds`: the report says only that it does not.
    #[must_use]
    pub(crate) fn holds(holds: impl Fn(&Val) -> bool + 'static) -> Check {
        Check(Checking::Holds(Rc::new(holds)))
    }
}

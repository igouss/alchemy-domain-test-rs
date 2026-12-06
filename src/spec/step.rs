//! A spec's steps, as a [`DynSpec`](crate::dynamic::DynSpec) records them:
//! only what a client of the system does and observes.

use crate::driver::{CommandRef, QueryRef};
use crate::dynamic::{Advance, ClockAt, Key, Name, ServiceKey, Val};
use crate::query::PageOptions;
use crate::story::{Check, Dialect, QueryExpect, Shown, summarize};

use super::probe::ProbeCheck;
use std::any::Any;
use std::fmt::Debug;
use std::rc::Rc;

/// One step of a spec.
#[derive(Clone)]
pub(crate) enum SpecStep {
    /// A command sent to set the system up: it must be accepted.
    Setup {
        command: CommandRef,
        value: Val,
    },
    /// A command whose outcome the steps after it assert.
    When {
        command: CommandRef,
        value: Val,
    },
    Replied {
        reply: Val,
    },
    Rejected {
        rejection: Val,
    },
    Query(Rc<QueryStep>),
    Provide {
        service: Name,
        key: ServiceKey,
        value: Rc<dyn Any>,
        /// The value, as the spec is written.
        shown: Rc<dyn Debug>,
    },
    Clock {
        at: ClockAt,
    },
    Advance {
        by: Advance,
    },
    /// A check of what the system holds, named, that reads it through a probe.
    Holds {
        name: Name,
        check: ProbeCheck,
    },
}

/// A query a step asks, and what it expects of the answer.
pub(crate) struct QueryStep {
    pub(crate) query: QueryRef,
    pub(crate) input: Val,
    /// The page the step asks for. `None`: a typed spec's `query`,
    /// `query_is` or `query_rejected`, which ask a paged query its first
    /// page at its default size.
    pub(crate) page: Option<PageOptions>,
    /// What it expects, as the spec is written.
    pub(crate) expecting: Expecting,
    /// What it expects, on the step's line (`: answer`), or nothing.
    pub(crate) shown: Option<Shown>,
    pub(crate) expect: QueryExpect,
}

/// What a query step expects, as the spec is written.
pub(crate) enum Expecting {
    /// An answer that passes the check: a value, or a pattern.
    Answer(Check),
    /// A page whose rows (of the type named) pass the checks, in order, and no more.
    Rows {
        row: &'static str,
        checks: Vec<Check>,
    },
    /// An answer that passes a check the spec's code holds.
    Holds,
    /// A rejection, which a `rejected` step asserts next.
    Rejection,
}

impl SpecStep {
    /// The step's kind, as the report names it.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            SpecStep::Setup { .. } => "Setup",
            SpecStep::When { .. } => "When",
            SpecStep::Replied { .. } => "Replied",
            SpecStep::Rejected { .. } => "Rejected",
            SpecStep::Query(_) => "Query",
            SpecStep::Provide { .. } => "Provide",
            SpecStep::Clock { .. } => "Clock",
            SpecStep::Advance { .. } => "Advance",
            SpecStep::Holds { .. } => "Holds",
        }
    }

    /// A one-line summary of the step, before it runs.
    pub(crate) fn describe(&self, dialect: &dyn Dialect) -> String {
        match self {
            SpecStep::Setup { value, .. } | SpecStep::When { value, .. } => {
                summarize(dialect, value)
            }
            SpecStep::Replied { reply } => summarize(dialect, reply),
            SpecStep::Rejected { rejection } => summarize(dialect, rejection),
            SpecStep::Query(step) => format!(
                "{} {}{}",
                step.query.name(),
                summarize(dialect, &step.input),
                step.shown
                    .as_ref()
                    .map_or_else(String::new, |shown| format!(": {}", shown(dialect)))
            ),
            SpecStep::Provide { service, .. } => service.to_string(),
            SpecStep::Clock { at } => at.describe(),
            SpecStep::Advance { by } => by.describe(),
            SpecStep::Holds { name, .. } => name.to_string(),
        }
    }

    /// Whether every block it names is named by its Rust type: a typed
    /// spec's step, rather than one of a system defined at run time.
    pub(crate) fn is_typed(&self) -> bool {
        match self {
            SpecStep::Setup { command, .. } | SpecStep::When { command, .. } => {
                matches!(command.key, Key::Type(_))
            }
            SpecStep::Query(step) => matches!(step.query.key, Key::Type(_)),
            SpecStep::Provide { key, .. } => matches!(key, ServiceKey::Type(_)),
            SpecStep::Replied { .. }
            | SpecStep::Rejected { .. }
            | SpecStep::Clock { .. }
            | SpecStep::Advance { .. }
            | SpecStep::Holds { .. } => true,
        }
    }
}

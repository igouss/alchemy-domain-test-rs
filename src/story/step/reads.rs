//! What the steps that read the model expect: a [`Check`] of a value, and
//! how a query's answer, a view key's emitted events, a stream key's
//! entries and the run's resources are held against a step.

use crate::dynamic::{EmissionVal, EntryVal, Key, Val};
use crate::message::Matches;
use crate::model::Services;
use crate::query::PageOptions;
use crate::resources::Resources;
use crate::story::report::Compared;
use crate::story::{Dialect, StepFailed};
use std::fmt;
use std::rc::Rc;

use super::{Shown, clip, summarize};

/// What a step expects of a value (a state, a view key's state, a query's
/// answer, an emitted event, a row, a call's arguments): a value it equals,
/// a pattern it matches (which the report shows), or a check it passes.
#[derive(Clone)]
pub(crate) struct Check(pub(in crate::story) Checking);

impl std::fmt::Debug for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Check").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(in crate::story) enum Checking {
    /// A value or a pattern, which the report shows.
    Matches {
        expected: Rc<dyn Expectation>,
        matches: Rc<dyn Fn(&Val) -> bool>,
    },
    Holds(Rc<dyn Fn(&Val) -> bool>),
}

/// What a check that matches shows it expects: what a typed story expects, as Rust writes it
/// ([`Pattern`]), or one of the model's values, as the dialect writes it.
pub(in crate::story) trait Expectation {
    /// On the `expected` line of a failure, and in a written step.
    fn show(&self, dialect: &dyn Dialect) -> String;

    /// On one line of the step list.
    fn brief(&self, dialect: &dyn Dialect) -> String;
}

/// What a typed story expects, written as [`Matches::fmt_expected`] writes it in every dialect.
pub(in crate::story) struct Pattern<T>(pub(in crate::story) Rc<dyn Matches<T>>);

impl Expectation for Val {
    fn show(&self, dialect: &dyn Dialect) -> String {
        dialect.show(self)
    }

    fn brief(&self, dialect: &dyn Dialect) -> String {
        dialect.brief(self)
    }
}

impl<T: 'static> Expectation for Pattern<T> {
    fn show(&self, _: &dyn Dialect) -> String {
        fmt::from_fn(|f| self.0.fmt_expected(f)).to_string()
    }

    fn brief(&self, dialect: &dyn Dialect) -> String {
        self.show(dialect)
    }
}

/// How a check that the code holds shows in a list of expected values.
const PASSES_CHECK: &str = "a value that passes the check";

impl Check {
    pub(crate) fn passes(&self, actual: &Val) -> bool {
        match &self.0 {
            Checking::Matches { matches, .. } | Checking::Holds(matches) => matches(actual),
        }
    }

    /// Whether it expects a value or a pattern, which a report shows,
    /// rather than passing a check the code holds.
    pub(crate) fn shows_expected(&self) -> bool {
        matches!(self.0, Checking::Matches { .. })
    }

    /// What it expects, on one line of a report.
    pub(crate) fn expected(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches { expected, .. } => clip(&expected.brief(dialect), 80),
            Checking::Holds(_) => "a state that passes the check".to_string(),
        }
    }

    /// What it expects, as a list of expected values on an `expected` line
    /// shows it: the value or the pattern, or that it passes a check.
    pub(crate) fn show(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches { expected, .. } => expected.show(dialect),
            Checking::Holds(_) => PASSES_CHECK.to_string(),
        }
    }

    /// What it expects, as a list of expected values on one line shows it.
    pub(crate) fn brief(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches { expected, .. } => expected.brief(dialect),
            Checking::Holds(_) => PASSES_CHECK.to_string(),
        }
    }

    /// What it expects, on the step's line: `: value`, or nothing for a check.
    pub(crate) fn described(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches { expected, .. } => {
                format!(": {}", clip(&expected.brief(dialect), 80))
            }
            Checking::Holds(_) => String::new(),
        }
    }

    pub(crate) fn verify(
        &self,
        dialect: &dyn Dialect,
        label: &str,
        actual: &Val,
        fail: impl Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let message = match &self.0 {
            Checking::Matches { matches, .. } | Checking::Holds(matches) if matches(actual) => {
                return Ok(());
            }
            Checking::Matches { expected, .. } => format!(
                "{label}\n  expected {}\n  actual   {}",
                expected.show(dialect),
                dialect.show(actual)
            ),
            Checking::Holds(_) => {
                format!("{label} does not pass the check\n  actual   {}", dialect.show(actual))
            }
        };
        Err(fail(message).compared_about(label, self.expected(dialect), summarize(dialect, actual)))
    }
}

pub(crate) struct QueryStep {
    pub(crate) query: Key,
    pub(crate) input: Val,
    /// The page the step asks for. `None`: a typed story's `query`,
    /// `query_is` or `query_rejected`, which ask a paged query its first
    /// page at its default size.
    pub(crate) page: Option<PageOptions>,
    /// What it expects, as the story is written.
    pub(crate) expecting: Expecting,
    /// What it expects, on the step's line (`: answer`), or nothing.
    pub(crate) shown: Option<Shown>,
    pub(crate) expect: QueryExpect,
    /// What a typed story's query takes of what the story carries, beside
    /// what was provided so far; none in a dynamic story.
    pub(crate) carried: Option<Services>,
}

/// A client's read a step makes, judged by its validator, and what it
/// expects of what it reads.
pub(crate) struct ReadStep {
    pub(crate) read: ClientRead,
    pub(crate) key: String,
    pub(crate) expect: ReadExpect,
    /// What a typed story's read takes of what the story carries, beside
    /// what was provided so far; none in a dynamic story.
    pub(crate) carried: Option<Services>,
}

/// What a client's read expects.
pub(crate) enum ReadExpect {
    /// The validator lets the reader through, and what it reads passes the check.
    Reads(Check),
    /// The validator lets the reader through, and the key holds nothing:
    /// no event reached the view key, or the stream key has no entry.
    Nothing,
    /// The validator refuses the reader, which a `rejected` step asserts next.
    Rejection,
}

/// What a client reads: a view key's state, or a stream key's latest entry.
pub(crate) enum ClientRead {
    View(Key),
    Latest(Key),
}

impl ClientRead {
    pub(crate) fn of(&self) -> &Key {
        match self {
            ClientRead::View(key) | ClientRead::Latest(key) => key,
        }
    }
}

/// What a query step expects, as the story is written.
pub(crate) enum Expecting {
    /// An answer that passes the check: a value, or a pattern.
    Answer(Check),
    /// A page whose rows (of the type named) pass the checks, in order, and no more.
    Rows { row: &'static str, checks: Vec<Check> },
    /// An answer that passes a check the story's code holds.
    Holds,
    /// A rejection, which a `rejected` step asserts next.
    Rejection,
}

/// What a `query` step expects.
#[derive(Clone)]
pub(crate) enum QueryExpect {
    /// A rejection, which a `rejected` step may assert.
    Rejection,
    /// An answer: holds it (a `&dyn Any` of the query's output) against the
    /// step, with the step's label (`Name(input)`) and its way to fail.
    Answer(Rc<CheckAnswer>),
}

/// Holds a query's answer against its step, with the step's label and its
/// way to fail.
pub(crate) type CheckAnswer =
    dyn Fn(&dyn Dialect, &Val, &str, &dyn Fn(String) -> StepFailed) -> Result<(), StepFailed>;

/// Holds a view key's emitted events against an `emitted` step: the expected
/// and the actual, when they do not pass.
pub(in crate::story) type CheckEmitted =
    dyn Fn(&dyn Dialect, &[EmissionVal]) -> Result<(), Compared>;

/// Holds a stream key's entries, from the step's cursor (and with the step's
/// label), against a `streamed` step: the new cursor, or why it does not pass.
pub(in crate::story) type CheckEntries =
    dyn Fn(&dyn Dialect, &[EntryVal], usize, &str) -> Result<usize, Unstreamed>;

/// Why a stream key's entries from a step's cursor do not pass it: the stream key (its label),
/// and what it expected and got, as the dialect writes them.
pub(crate) enum Unstreamed {
    NotNothing { label: String, got: String },
    Differs { label: String, expected: String, actual: String },
}

impl fmt::Display for Unstreamed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unstreamed::NotNothing { label, got } => {
                write!(f, "expected nothing new on {label}, got {got}")
            }
            Unstreamed::Differs { label, expected, actual } => {
                write!(f, "on {label}\n  expected {expected}\n  actual   {actual}")
            }
        }
    }
}

/// Holds the run's resources against a step: why it does not pass.
pub(in crate::story) type CheckResources = dyn Fn(&Resources) -> Result<(), Unshared>;

/// Why the run's resources do not pass a step: the resource's type, which no handler shares, or
/// whose value does not pass the check.
pub(crate) enum Unshared {
    NoHandler(&'static str),
    Fails(&'static str),
}

impl fmt::Display for Unshared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unshared::NoHandler(resource) => {
                write!(f, "no handler of the model shares a {resource}")
            }
            Unshared::Fails(resource) => write!(f, "{resource} does not pass the check"),
        }
    }
}

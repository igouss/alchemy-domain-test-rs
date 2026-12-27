//! What the steps that read the model expect: a [`Check`] of a value, and
//! how a query's answer, a view key's state or emitted events, a stream key's
//! entries and the run's resources are held against a step.

use crate::Message;
use crate::dynamic::{EmissionVal, Key, Val};
use crate::message::Matches;
use crate::model::Services;
use crate::query::{Page, PageOptions};
use crate::resources::Resources;
use crate::story::{Dialect, StepFailed, Violation};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use super::{clip, one_line, summarize};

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

/// A matcher that checks a [`Val`] and describes what it expects in a dialect.
pub(in crate::story) trait Matcher {
    /// Whether `actual` matches.
    fn matches(&self, actual: &Val) -> bool;

    /// On the `expected` line of a failure, and in a written step.
    fn show(&self, dialect: &dyn Dialect) -> String;

    /// On one line of the step list.
    fn brief(&self, dialect: &dyn Dialect) -> String;
}

pub(in crate::story) type ValuePredicate = Rc<dyn Fn(&Val) -> Result<(), Option<Violation>>>;

#[derive(Clone)]
pub(in crate::story) enum Checking {
    /// A pattern or value matcher that also describes what it expects.
    Matches(Rc<dyn Matcher>),
    /// An arbitrary predicate whose expectation cannot be printed.
    Holds(ValuePredicate),
}

/// What a typed story expects, matched via [`Matches<T>`] and written as [`Matches::fmt_expected`].
pub(in crate::story) struct Pattern<T, M> {
    expected: M,
    target: PhantomData<fn(&T)>,
}

impl<T, M> Pattern<T, M> {
    pub(in crate::story) fn new(expected: M) -> Self {
        Self { expected, target: PhantomData }
    }
}

impl<T: 'static, M: Matches<T>> Matcher for Pattern<T, M> {
    fn matches(&self, actual: &Val) -> bool {
        actual.downcast_ref::<T>().is_some_and(|actual| self.expected.matches(actual))
    }

    fn show(&self, _: &dyn Dialect) -> String {
        fmt::from_fn(|f| self.expected.fmt_expected(f)).to_string()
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
            Checking::Matches(matcher) => matcher.matches(actual),
            Checking::Holds(holds) => holds(actual).is_ok(),
        }
    }

    /// Whether it expects a value or a pattern, which a report shows,
    /// rather than passing a check the code holds.
    pub(crate) fn shows_expected(&self) -> bool {
        match &self.0 {
            Checking::Matches(_) => true,
            Checking::Holds(_) => false,
        }
    }

    /// What it expects, on one line of a report.
    pub(crate) fn expected(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches(matcher) => clip(&matcher.brief(dialect), 80),
            Checking::Holds(_) => "a state that passes the check".to_string(),
        }
    }

    /// What it expects, as a list of expected values on an `expected` line
    /// shows it: the value or the pattern, or that it passes a check.
    pub(crate) fn show(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches(matcher) => matcher.show(dialect),
            Checking::Holds(_) => PASSES_CHECK.to_string(),
        }
    }

    /// What it expects, as a list of expected values on one line shows it.
    pub(crate) fn brief(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches(matcher) => matcher.brief(dialect),
            Checking::Holds(_) => PASSES_CHECK.to_string(),
        }
    }

    /// What it expects, on the step's line: `: value`, or nothing for a check.
    pub(crate) fn described(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches(matcher) => format!(": {}", clip(&matcher.brief(dialect), 80)),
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
            Checking::Matches(matcher) => {
                if matcher.matches(actual) {
                    return Ok(());
                }
                format!(
                    "{label}\n  expected {}\n  actual   {}",
                    matcher.show(dialect),
                    dialect.show(actual)
                )
            }
            Checking::Holds(holds) => match holds(actual) {
                Ok(()) => return Ok(()),
                Err(Some(why)) => return Err(fail(format!("{label}: {why}"))),
                Err(None) => {
                    format!("{label} does not pass the check\n  actual   {}", dialect.show(actual))
                }
            },
        };
        Err(fail(message).compared_about(label, self.expected(dialect), summarize(dialect, actual)))
    }
}

pub(in crate::story) fn briefs(dialect: &dyn Dialect, checks: &[Check], none: &str) -> String {
    let expected: Vec<String> = checks.iter().map(|check| check.brief(dialect)).collect();
    one_line(&expected, none)
}

pub(in crate::story) fn listed(dialect: &dyn Dialect, checks: &[Check]) -> String {
    let shown: Vec<String> = checks.iter().map(|check| check.show(dialect)).collect();
    dialect.list(&shown)
}

/// Extracts the rows of a paged query's [`Page`] answer as erased values.
pub(crate) type RowExtractor = Rc<dyn Fn(&Val) -> Option<Vec<Val>>>;

/// Extract the rows of a [`Page<Row>`] stored in a [`Val`].
pub(crate) fn rows_extract<Row: Message>() -> RowExtractor {
    Rc::new(|actual: &Val| {
        actual
            .downcast_ref::<Page<Row>>()
            .map(|page| page.entries.iter().cloned().map(Val::new).collect())
    })
}

pub(crate) struct QueryStep {
    pub(crate) query: Key,
    pub(crate) input: Val,
    /// The page the step asks for. `None`: a typed story's `query`,
    /// `query_is` or `query_rejected`, which ask a paged query its first
    /// page at its default size.
    pub(crate) page: Option<PageOptions>,
    pub(crate) expect: QueryExpect,
    /// What a typed story's query takes of what the story carries, beside
    /// what was provided so far; none in a dynamic story.
    pub(crate) carried: Option<Services>,
}

/// What a `query` step expects.
#[derive(Clone)]
pub(crate) enum QueryExpect {
    /// An answer that passes the check: a value, a pattern, or a predicate.
    Answer(Check),
    /// A page whose rows (of the type named) pass the checks, in order, and no more.
    Rows { row: &'static str, checks: Vec<Check>, extract: RowExtractor },
    /// An answer that passes a check closure returning `Result<(), Violation>`.
    Holds(Rc<CheckAnswer>),
    /// A rejection, which a `rejected` step asserts next.
    Rejection,
}

impl QueryExpect {
    /// What the step expects on its summary line (`: answer`), or nothing.
    pub(crate) fn shown(&self, dialect: &dyn Dialect) -> Option<String> {
        match self {
            QueryExpect::Answer(check) => check.shows_expected().then(|| check.expected(dialect)),
            QueryExpect::Rows { checks, .. } => Some(briefs(dialect, checks, "no rows")),
            QueryExpect::Holds(_) | QueryExpect::Rejection => None,
        }
    }
}

/// Holds a query's answer against its step, with the step's label and its
/// way to fail.
pub(crate) type CheckAnswer =
    dyn Fn(&dyn Dialect, &Val, &str, &dyn Fn(String) -> StepFailed) -> Result<(), StepFailed>;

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

/// What a `view` step expects of a view key's state.
#[derive(Clone)]
pub(crate) enum ViewExpect {
    /// The view key exists and its state passes `Check`.
    Exists(Check),
    /// No event has reached this view key.
    Absent,
}

/// Predicate over the emissions a view key produced.
pub(crate) type EmissionPredicate = Rc<dyn Fn(&[EmissionVal]) -> Result<(), Option<Violation>>>;

/// What an `emitted` step expects of a view key's emitted events.
#[derive(Clone)]
pub(crate) enum EmittedExpect {
    /// Every emitted event, in order, passes the check at its place.
    Events(Vec<Check>),
    /// The emitted events slice passes a predicate.
    Holds(EmissionPredicate),
}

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
    Violated(&'static str, Violation),
}

impl fmt::Display for Unshared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unshared::NoHandler(resource) => {
                write!(f, "no handler of the model shares a {resource}")
            }
            Unshared::Fails(resource) => write!(f, "{resource} does not pass the check"),
            Unshared::Violated(resource, why) => write!(f, "{resource}: {why}"),
        }
    }
}

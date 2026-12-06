//! What the steps that read the model expect: a [`Check`] of a value, and
//! how a query's answer, a view key's emitted events, a stream key's
//! entries and the run's resources are held against a step.

use crate::dynamic::{EmissionVal, EntryVal, Val};
use crate::resources::Resources;
use crate::story::{Dialect, StepFailed};
use std::fmt::Debug;
use std::rc::Rc;

use super::summarize;

/// What a step expects of a value (a state, a view key's state, a query's
/// answer, an emitted event, a row): a value it equals, a pattern it
/// matches (which the report shows), or a check it passes.
#[derive(Clone)]
pub struct Check(pub(in crate::story) Checking);

impl std::fmt::Debug for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Check").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(in crate::story) enum Checking {
    /// A value or a pattern, which the report shows.
    Matches {
        expected: Rc<dyn Debug>,
        matches: Rc<dyn Fn(&Val) -> bool>,
    },
    Holds(Rc<dyn Fn(&Val) -> bool>),
}

impl Check {
    /// The value equals `expected`: of its type, and `==`.
    #[must_use]
    pub fn equals(expected: Val) -> Check {
        let shown = expected.clone();
        Check(Checking::Matches {
            expected: Rc::new(shown),
            matches: Rc::new(move |actual: &Val| *actual == expected),
        })
    }

    /// The value passes `matches`, a pattern the report shows as `shown`.
    #[must_use]
    pub fn matching(
        shown: impl Debug + 'static,
        matches: impl Fn(&Val) -> bool + 'static,
    ) -> Check {
        Check(Checking::Matches {
            expected: Rc::new(shown),
            matches: Rc::new(matches),
        })
    }

    /// The value passes `holds`: the report says only that it does not.
    #[must_use]
    pub fn holds(holds: impl Fn(&Val) -> bool + 'static) -> Check {
        Check(Checking::Holds(Rc::new(holds)))
    }

    /// Whether `actual` passes.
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
            Checking::Matches { expected, .. } => summarize(dialect, &**expected),
            Checking::Holds(_) => "a state that passes the check".to_string(),
        }
    }

    /// What it expects, as a list of expected values shows it: the value or
    /// the pattern, or that it passes a check.
    pub(crate) fn shown(&self) -> &dyn Debug {
        match &self.0 {
            Checking::Matches { expected, .. } => &**expected,
            Checking::Holds(_) => &PassesCheck,
        }
    }

    /// What it expects, on the step's line: `: value`, or nothing for a check.
    pub(crate) fn described(&self, dialect: &dyn Dialect) -> String {
        match &self.0 {
            Checking::Matches { expected, .. } => format!(": {}", summarize(dialect, &**expected)),
            Checking::Holds(_) => String::new(),
        }
    }

    /// Hold `actual` against the check: the step's failure, when it does not pass.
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
                dialect.show(&**expected),
                dialect.show(actual)
            ),
            Checking::Holds(_) => format!(
                "{label} does not pass the check\n  actual   {}",
                dialect.show(actual)
            ),
        };
        Err(fail(message)
            .compared(self.expected(dialect), summarize(dialect, actual))
            .labelled(label))
    }
}

/// A check's place in a list of expected values.
struct PassesCheck;

impl Debug for PassesCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a value that passes the check")
    }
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
    dyn Fn(&dyn Dialect, &[EmissionVal]) -> Result<(), (String, String)>;

/// Holds a stream key's entries, from the step's cursor (and with the step's
/// label), against a `streamed` step: the new cursor, or why it does not pass.
pub(in crate::story) type CheckEntries =
    dyn Fn(&dyn Dialect, &[EntryVal], usize, &str) -> Result<usize, String>;

/// Holds the run's resources against a step: why it does not pass.
pub(in crate::story) type CheckResources = dyn Fn(&Resources) -> Result<(), String>;

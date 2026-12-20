//! What the last `when` or query answered, for the steps after it to
//! assert. A story's run in memory and its run on a driver keep it alike,
//! so `replied`, `rejected` and a query's answer read, and fail, the same
//! in both.

use crate::Exit;
use crate::dynamic::Val;

use super::step::{briefs, listed};
use super::{
    Dialect, Fail, Outcome, QueryExpect, ReadExpect, StepFailed, summarize, summarize_all,
};

struct Refused<'a> {
    name: &'a str,
    step: usize,
    what: String,
    rejection: Val,
    expects_rejection: bool,
}
pub(crate) struct QueryAnswer<'a> {
    /// What was asked, as a rejection no step asserts names it: `the query AccountTotal`.
    pub what: String,
    pub query: &'a str,
    pub input: &'a Val,
    pub answer: Exit<Val, Val>,
    pub expect: &'a QueryExpect,
}

/// A client's read a step made, and how it answered: what the key held,
/// if anything, once the validator let the reader through.
pub(crate) struct ReadAnswer<'a> {
    /// What was read, as a rejection no step asserts names it: `the read of AccountSummary`.
    pub what: String,
    /// The view's or the stream's name.
    pub of: &'a str,
    pub key: &'a str,
    pub answer: Exit<Option<Val>, Val>,
    pub expect: &'a ReadExpect,
}

/// What the last command or query answered, and any rejection no step asserted yet.
#[derive(Default)]
pub(crate) enum Replies {
    #[default]
    None,
    Accepted(Val),
    /// What the last query or read answered, as a report shows it in brief.
    Answered(String),
    UnassertedRejection {
        step: usize,
        what: String,
        rejection: Val,
    },
    AssertedRejection(Val),
}

impl Replies {
    /// A command was sent at `step`, and ended so: a rejection must be
    /// asserted by the next step.
    pub(crate) fn sent(&mut self, step: usize, outcome: Outcome) {
        *self = match outcome {
            Outcome::Accepted(reply) => Replies::Accepted(reply),
            Outcome::Rejected(rejection) => {
                Replies::UnassertedRejection { step, what: "the command".to_string(), rejection }
            }
        };
    }

    /// The rejection no step asserted, as the failure it is: before any
    /// step but a `rejected`, and after the last.
    pub(crate) fn unasserted(&self, dialect: &dyn Dialect) -> Option<StepFailed> {
        let Replies::UnassertedRejection { step, what, rejection } = self else {
            return None;
        };
        Some(
            StepFailed::at_step(
                *step,
                format!("{what} was rejected with {}, which no step asserts", rejection.tag()),
            )
            .with_detail(format!("rejected {}", summarize(dialect, rejection))),
        )
    }

    /// Before a step: the rejection no step asserted, as the failure it is,
    /// unless the step is a `rejected` one, which asserts it.
    pub(crate) fn before_step(
        &self,
        dialect: &dyn Dialect,
        rejected: bool,
    ) -> Result<(), StepFailed> {
        if rejected {
            return Ok(());
        }
        self.unasserted(dialect).map_or(Ok(()), Err)
    }

    /// A `rejected` step: the last command or query was rejected with exactly `rejection`.
    pub(crate) fn rejected(
        &mut self,
        dialect: &dyn Dialect,
        rejection: &Val,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let brief = |value: &Val| summarize(dialect, value);
        let actual = match self {
            Replies::Answered(answer) => {
                return Err(fail("expected a rejection, the query was answered".to_string())
                    .compared(brief(rejection), format!("answered {answer}")));
            }
            Replies::Accepted(reply) => {
                return Err(fail("expected a rejection, the command was accepted".to_string())
                    .compared(brief(rejection), format!("accepted {}", brief(reply))));
            }
            Replies::None => {
                return Err(fail("expected a rejection, the command was never sent".to_string())
                    .compared(brief(rejection), "never sent"));
            }
            Replies::UnassertedRejection { rejection: actual, .. }
            | Replies::AssertedRejection(actual) => actual,
        };
        if rejection != actual {
            return Err(fail(format!(
                "expected {}, got {}",
                dialect.show(rejection),
                dialect.show(actual)
            ))
            .compared(brief(rejection), brief(actual)));
        }
        if matches!(self, Replies::UnassertedRejection { .. })
            && let Replies::UnassertedRejection { rejection, .. } = std::mem::take(self)
        {
            *self = Replies::AssertedRejection(rejection);
        }
        Ok(())
    }

    /// A `replied` step: the last command was accepted with exactly `reply`.
    pub(crate) fn replied(
        &self,
        dialect: &dyn Dialect,
        reply: &Val,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        match self {
            Replies::Answered(_) => Err(fail(
                "the last step asked a query; replied asserts a command's reply".to_string(),
            )),
            Replies::Accepted(actual) => {
                if reply != actual {
                    return Err(fail(format!(
                        "expected {}, got {}",
                        dialect.show(reply),
                        dialect.show(actual)
                    ))
                    .compared(summarize(dialect, reply), summarize(dialect, actual)));
                }
                Ok(())
            }
            Replies::None | Replies::UnassertedRejection { .. } | Replies::AssertedRejection(_) => {
                Err(fail("the last command was not accepted".to_string()))
            }
        }
    }

    /// A `query` step at `step` was answered: held against what the step
    /// expects. A rejection must be asserted by the next step, unless the
    /// step expected an answer.
    pub(crate) fn asked(
        &mut self,
        dialect: &dyn Dialect,
        step: usize,
        asked: QueryAnswer<'_>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let QueryAnswer { what, query, input, answer, expect } = asked;
        let expects_rejection = matches!(expect, QueryExpect::Rejection);
        let answer = match answer {
            Exit::Success(answer) => answer,
            Exit::Failure(rejection) => {
                let refused = Refused { name: query, step, what, rejection, expects_rejection };
                return self.refused(dialect, refused, fail);
            }
            Exit::Die(defect) => return Err(fail(format!("{query} died: {defect}"))),
        };
        let brief = summarize(dialect, &answer);
        if matches!(expect, QueryExpect::Rejection) {
            return Err(fail(format!("expected {query} to be rejected, it answered"))
                .compared("a rejection", brief));
        }
        *self = Replies::Answered(brief);
        let label = format!("{query}({})", summarize(dialect, input));
        match expect {
            QueryExpect::Rejection => Ok(()),
            QueryExpect::Answer(check) => check.verify(dialect, &label, &answer, fail),
            QueryExpect::Rows { checks, extract, .. } => {
                let rows = extract(&answer)
                    .ok_or_else(|| fail(format!("{label} answered another type")))?;
                if checks.len() == rows.len()
                    && checks.iter().zip(&rows).all(|(check, row)| check.passes(row))
                {
                    return Ok(());
                }
                let got: Vec<String> = rows.iter().map(|row| dialect.show(row)).collect();
                Err(fail(format!(
                    "{label}\n  expected {}\n  actual   {}",
                    listed(dialect, checks),
                    dialect.list(&got)
                ))
                .compared_about(
                    label,
                    briefs(dialect, checks, "no rows"),
                    summarize_all(dialect, &rows, "no rows"),
                ))
            }
            QueryExpect::Holds(check) => check(dialect, &answer, &label, &fail),
        }
    }

    /// A client's read at `step` answered: held against what the step
    /// expects, as a query's answer is. A rejection must be asserted by the
    /// next step, unless the step expected the read to be let through.
    pub(crate) fn read(
        &mut self,
        dialect: &dyn Dialect,
        step: usize,
        read: ReadAnswer<'_>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let ReadAnswer { what, of, key, answer, expect } = read;
        let expects_rejection = matches!(expect, ReadExpect::Rejection);
        let found = match answer {
            Exit::Success(found) => found,
            Exit::Failure(rejection) => {
                let refused = Refused { name: of, step, what, rejection, expects_rejection };
                return self.refused(dialect, refused, fail);
            }
            Exit::Die(defect) => return Err(fail(format!("{of} died: {defect}"))),
        };
        let brief =
            found.as_ref().map_or_else(|| "none".to_string(), |found| summarize(dialect, found));
        if matches!(expect, ReadExpect::Rejection) {
            return Err(fail(format!("expected {of} to be rejected, it answered"))
                .compared("a rejection", brief));
        }
        *self = Replies::Answered(brief);
        let label = format!("{of}({})", summarize(dialect, &Val::new(key.to_string())));
        match (expect, found) {
            (ReadExpect::Rejection, _) | (ReadExpect::Nothing, None) => Ok(()),
            (ReadExpect::Reads(check), Some(found)) => check.verify(dialect, &label, &found, fail),
            (ReadExpect::Reads(check), None) => {
                Err(fail(format!("{label}\n  expected {}\n  actual   none", check.show(dialect)))
                    .compared_about(label, check.expected(dialect), "none"))
            }
            (ReadExpect::Nothing, Some(found)) => {
                Err(fail(format!("{label}\n  expected none\n  actual   {}", dialect.show(&found)))
                    .compared_about(label, "none", summarize(dialect, &found)))
            }
        }
    }

    /// The query or the read of `name` was refused: a failure of a step
    /// that expected an answer, else what the next step asserts.
    fn refused(
        &mut self,
        dialect: &dyn Dialect,
        refused: Refused<'_>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let Refused { name, step, what, rejection, expects_rejection } = refused;
        if !expects_rejection {
            return Err(fail(format!("{name} was rejected with {}", dialect.show(&rejection)))
                .compared("a result", format!("rejected {}", summarize(dialect, &rejection))));
        }
        *self = Replies::UnassertedRejection { step, what, rejection };
        Ok(())
    }
}

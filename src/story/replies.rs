//! What the last `when` or query answered, for the steps after it to
//! assert. A story's run in memory and its run on a driver keep it alike,
//! so `replied`, `rejected` and a query's answer read, and fail, the same
//! in both.

use crate::dynamic::Val;
use crate::message::Exit;

use super::{Dialect, Outcome, QueryExpect, ReadExpect, StepFailed, summarize};

/// A query a step asked, and how it answered.
pub(crate) struct QueryAnswer<'a> {
    /// What was asked, as a rejection no step asserts names it: `the query AccountTotal`.
    pub what: String,
    /// The query's name.
    pub query: &'a str,
    pub input: &'a Val,
    pub answer: Exit<Val, Val>,
    /// What the step expects of it.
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

/// A rejection no step asserted yet: its step, the rejection, and who rejected it.
struct Unasserted {
    step: usize,
    rejection: Val,
    what: String,
}

/// What the last command or query answered, and the rejection no step
/// asserted yet.
#[derive(Default)]
pub(crate) struct Replies {
    last: Option<Outcome>,
    /// What the last query or read answered, as a report shows it in brief,
    /// when the last command or query was a query or a read that answered.
    answered: Option<String>,
    unasserted: Option<Unasserted>,
}

impl Replies {
    /// A command was sent at `step`, and ended so: a rejection must be
    /// asserted by the next step.
    pub(crate) fn sent(&mut self, step: usize, outcome: Outcome) {
        if let Outcome::Rejected(rejection) = &outcome {
            self.unasserted = Some(Unasserted {
                step,
                rejection: rejection.clone(),
                what: "the command".to_string(),
            });
        }
        self.last = Some(outcome);
        self.answered = None;
    }

    /// The rejection no step asserted, as the failure it is: before any
    /// step but a `rejected`, and after the last.
    pub(crate) fn unasserted(&self, dialect: &dyn Dialect) -> Option<StepFailed> {
        let rejected = self.unasserted.as_ref()?;
        Some(StepFailed {
            step: rejected.step,
            message: format!(
                "{} was rejected with {}, which no step asserts",
                rejected.what,
                rejected.rejection.tag()
            ),
            detail: Some(format!("rejected {}", summarize(dialect, &rejected.rejection))),
            ..Default::default()
        })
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
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let brief = |value: &Val| summarize(dialect, value);
        if let Some(answer) = &self.answered {
            return Err(fail("expected a rejection, the query was answered".to_string())
                .compared(brief(rejection), format!("answered {answer}")));
        }
        let actual = match &self.last {
            Some(Outcome::Rejected(actual)) => actual,
            Some(Outcome::Accepted(reply)) => {
                return Err(fail("expected a rejection, the command was accepted".to_string())
                    .compared(brief(rejection), format!("accepted {}", brief(reply))));
            }
            None => {
                return Err(fail("expected a rejection, the command was never sent".to_string())
                    .compared(brief(rejection), "never sent"));
            }
        };
        if rejection != actual {
            return Err(fail(format!(
                "expected {}, got {}",
                dialect.show(rejection),
                dialect.show(actual)
            ))
            .compared(brief(rejection), brief(actual)));
        }
        self.unasserted = None;
        Ok(())
    }

    /// A `replied` step: the last command was accepted with exactly `reply`.
    pub(crate) fn replied(
        &self,
        dialect: &dyn Dialect,
        reply: &Val,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        if self.answered.is_some() {
            return Err(fail(
                "the last step asked a query; replied asserts a command's reply".to_string(),
            ));
        }
        let Some(Outcome::Accepted(actual)) = &self.last else {
            return Err(fail("the last command was not accepted".to_string()));
        };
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

    /// A `query` step at `step` was answered: held against what the step
    /// expects. A rejection must be asserted by the next step, unless the
    /// step expected an answer.
    pub(crate) fn asked(
        &mut self,
        dialect: &dyn Dialect,
        step: usize,
        asked: QueryAnswer<'_>,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let QueryAnswer { what, query, input, answer, expect } = asked;
        let expects_rejection = matches!(expect, QueryExpect::Rejection);
        let answer = match answer {
            Exit::Success(answer) => answer,
            Exit::Failure(refused) => {
                let refused = Unasserted { step, rejection: refused, what };
                return self.refused(dialect, query, refused, expects_rejection, fail);
            }
            Exit::Die(defect) => return Err(fail(format!("{query} died: {defect}"))),
        };
        let brief = self.answering(summarize(dialect, &answer));
        match expect {
            QueryExpect::Rejection => {
                Err(fail(format!("expected {query} to be rejected, it answered"))
                    .compared("a rejection", brief))
            }
            QueryExpect::Answer(check) => {
                let label = format!("{query}({})", summarize(dialect, input));
                check(dialect, &answer, &label, fail)
            }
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
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let ReadAnswer { what, of, key, answer, expect } = read;
        let expects_rejection = matches!(expect, ReadExpect::Rejection);
        let found = match answer {
            Exit::Success(found) => found,
            Exit::Failure(refused) => {
                let refused = Unasserted { step, rejection: refused, what };
                return self.refused(dialect, of, refused, expects_rejection, fail);
            }
            Exit::Die(defect) => return Err(fail(format!("{of} died: {defect}"))),
        };
        let brief = self.answering(
            found.as_ref().map_or_else(|| "none".to_string(), |found| summarize(dialect, found)),
        );
        let label = format!("{of}({})", summarize(dialect, &Val::new(key.to_string())));
        match (expect, found) {
            (ReadExpect::Rejection, _) => {
                Err(fail(format!("expected {of} to be rejected, it answered"))
                    .compared("a rejection", brief))
            }
            (ReadExpect::Reads(check), Some(found)) => check.verify(dialect, &label, &found, fail),
            (ReadExpect::Reads(check), None) => {
                Err(fail(format!("{label}\n  expected {}\n  actual   none", check.show(dialect)))
                    .compared(check.expected(dialect), "none")
                    .labelled(label))
            }
            (ReadExpect::Nothing, None) => Ok(()),
            (ReadExpect::Nothing, Some(found)) => {
                Err(fail(format!("{label}\n  expected none\n  actual   {}", dialect.show(&found)))
                    .compared("none", summarize(dialect, &found))
                    .labelled(label))
            }
        }
    }

    /// The last query or read answered what `brief` shows, which a
    /// `rejected` or `replied` step after it reads.
    fn answering(&mut self, brief: String) -> String {
        self.last = None;
        self.answered = Some(brief.clone());
        brief
    }

    /// The query or the read of `name` was refused: a failure of a step
    /// that expected an answer, else what the next step asserts.
    fn refused(
        &mut self,
        dialect: &dyn Dialect,
        name: &str,
        refused: Unasserted,
        expects_rejection: bool,
        fail: &dyn Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let rejection = refused.rejection.clone();
        if !expects_rejection {
            return Err(fail(format!("{name} was rejected with {}", dialect.show(&rejection)))
                .compared("a result", format!("rejected {}", summarize(dialect, &rejection))));
        }
        self.unasserted = Some(refused);
        self.last = Some(Outcome::Rejected(rejection));
        self.answered = None;
        Ok(())
    }
}

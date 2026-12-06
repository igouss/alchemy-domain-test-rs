//! What the last `when` or query answered, for the steps after it to
//! assert. A story's run and a spec's keep it alike, so `replied`,
//! `rejected` and a query's answer read, and fail, the same in both.

use crate::dynamic::Val;
use crate::message::Exit;

use super::{Dialect, Outcome, QueryExpect, StepFailed, summarize};

/// A query a step asked, and how it answered.
pub(crate) struct QueryAnswer<'a> {
    /// The query's name.
    pub query: &'a str,
    pub input: &'a Val,
    pub answer: Exit<Val, Val>,
    /// What the step expects of it.
    pub expect: &'a QueryExpect,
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
    /// What the last query answered, when the last command or query was a query that answered.
    answered: Option<Val>,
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

    /// A step ran that a `replied` or a `rejected` does not assert (a
    /// spec's `setup`): the steps after it find nothing sent.
    pub(crate) fn forget(&mut self) {
        self.last = None;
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
            detail: Some(format!(
                "rejected {}",
                summarize(dialect, &rejected.rejection)
            )),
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
            return Err(
                fail("expected a rejection, the query was answered".to_string())
                    .compared(brief(rejection), format!("answered {}", brief(answer))),
            );
        }
        let actual = match &self.last {
            Some(Outcome::Rejected(actual)) => actual,
            Some(Outcome::Accepted(reply)) => {
                return Err(
                    fail("expected a rejection, the command was accepted".to_string())
                        .compared(brief(rejection), format!("accepted {}", brief(reply))),
                );
            }
            None => {
                return Err(
                    fail("expected a rejection, the command was never sent".to_string())
                        .compared(brief(rejection), "never sent"),
                );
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
        let QueryAnswer {
            query,
            input,
            answer,
            expect,
        } = asked;
        match answer {
            Exit::Die(defect) => Err(fail(format!("{query} died: {defect}"))),
            Exit::Failure(rejection) => {
                if let QueryExpect::Answer(_) = expect {
                    return Err(fail(format!(
                        "{query} was rejected with {}",
                        dialect.show(&rejection)
                    ))
                    .compared(
                        "a result",
                        format!("rejected {}", summarize(dialect, &rejection)),
                    ));
                }
                self.unasserted = Some(Unasserted {
                    step,
                    rejection: rejection.clone(),
                    what: format!("the query {query}"),
                });
                self.last = Some(Outcome::Rejected(rejection));
                self.answered = None;
                Ok(())
            }
            Exit::Success(answer) => {
                self.last = None;
                self.answered = Some(answer.clone());
                match expect {
                    QueryExpect::Rejection => Err(fail(format!(
                        "expected {query} to be rejected, it answered"
                    ))
                    .compared("a rejection", summarize(dialect, &answer))),
                    QueryExpect::Answer(check) => {
                        let label = format!("{query}({})", summarize(dialect, input));
                        check(dialect, &answer, &label, fail)
                    }
                }
            }
        }
    }
}

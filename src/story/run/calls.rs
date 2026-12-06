//! The steps about calls to external operations: `call`, `answer` and
//! `returned`.

use crate::dynamic::Val;
use crate::message::Exit;
use crate::story::{Ended, Ending, Op, StepFailed, named};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    fn stubbed(&self, op: &Op) -> bool {
        self.config.wiring.stubs(&op.operation.key)
    }

    pub(super) fn call(
        &self,
        op: &Op,
        matches: &dyn Fn(&Val) -> bool,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let name = op.name();
        let mut inner = self.rt.borrow_mut();
        let inner = &mut *inner;
        if let Some(tag) = &op.tag {
            if named(&inner.observed, tag) {
                return Err(fail(format!("\"{tag}\" already names a call")));
            }
            if named(&inner.calls, tag) {
                return Err(fail(format!("\"{tag}\" already names a pending call")));
            }
        }
        // Calls are kept in the order they were made: each is matched once, earliest first.
        if self.stubbed(op) {
            op.check(dialect, &mut inner.calls, matches)
                .map_err(|pending| {
                    fail(format!(
                        "no unmatched pending call to {name} passes the check; pending: {pending}"
                    ))
                })
        } else {
            op.check(dialect, &mut inner.observed, matches)
                .map_err(|made| {
                    fail(format!(
                        "no unmatched call to {name} passes the check; made: {made}"
                    ))
                })
        }
    }

    pub(super) async fn answer(
        &mut self,
        op: &Op,
        answer: &Exit<Val, Val>,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        if !self.stubbed(op) {
            return Err(fail(format!(
                "{} is not stubbed, so its calls run for real; assert how one ended with returned, failed or died",
                op.name()
            )));
        }
        {
            let mut inner = self.rt.borrow_mut();
            let at = op
                .find(self.dialect(), &inner.calls, "pending", "answer")
                .map_err(fail)?;
            let call = inner.calls.remove(at);
            *call.how.slot.borrow_mut() = Some(answer.clone());
            inner.wake(call.how.task);
        }
        self.settle().await
    }

    pub(super) fn returned(
        &self,
        op: &Op,
        expected: &Ending,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        if self.stubbed(op) {
            return Err(fail(format!(
                "{} is stubbed; answer its calls with succeed, fail or die",
                op.name()
            )));
        }
        let mut inner = self.rt.borrow_mut();
        let at = op
            .find(dialect, &inner.observed, "unasserted", "assert")
            .map_err(fail)?;
        let call = &inner.observed[at];
        let shown = call.shown(&|args| dialect.show(args));
        let Some(actual) = &call.how.exit else {
            return Err(fail(format!("{shown} has not ended")));
        };
        if !expected.matches(actual) {
            let expected = match expected {
                Ending::Returned(value) => Ended::Returned(value),
                Ending::Failed(error) => Ended::Failed(error),
                Ending::Died => Ended::Died,
            };
            return Err(fail(format!(
                "{shown}\n  expected {}\n  actual   {}",
                dialect.ended(expected),
                dialect.ended(ended(actual))
            )));
        }
        inner.observed.remove(at);
        Ok(())
    }
}

/// How a call ended, as a dialect writes it.
fn ended(answer: &Exit<Val, Val>) -> Ended<'_> {
    match answer {
        Exit::Success(value) => Ended::Returned(value),
        Exit::Failure(error) => Ended::Failed(error),
        Exit::Die(_) => Ended::Died,
    }
}

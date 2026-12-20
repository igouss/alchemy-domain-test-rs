use crate::Exit;
use crate::dynamic::Val;
use crate::runtime::CallOutcome;
use crate::story::{Among, Check, Ended, Ending, Op, StepFailed, named};

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    fn stubbed(&self, op: &Op) -> bool {
        self.config.wiring.stubs(&op.operation.key)
    }

    pub(super) fn call(&self, op: &Op, check: &Check, fail: impl Fail) -> Result<(), StepFailed> {
        let dialect = self.dialect();
        let mut inner = self.rt.state_mut();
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
        let checked = if self.stubbed(op) {
            op.check(dialect, Among::Pending, inner.calls.make_contiguous(), check)
        } else {
            op.check(dialect, Among::Unasserted, &mut inner.observed, check)
        };
        checked.map_err(|unmatched| fail(unmatched.to_string()))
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
            let mut inner = self.rt.state_mut();
            let at = (op.find(self.dialect(), Among::Pending, inner.calls.make_contiguous()))
                .map_err(|not_found| fail(not_found.to_string()))?;
            if let Some(call) = inner.calls.remove(at) {
                inner.call_answers.insert(call.how.id, answer.clone());
                inner.wake(call.how.task);
            }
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
        let mut inner = self.rt.state_mut();
        let at = (op.find(dialect, Among::Unasserted, &inner.observed))
            .map_err(|not_found| fail(not_found.to_string()))?;
        let call = &inner.observed[at];
        let shown = call.shown(&|args| dialect.show(args));
        let CallOutcome::Completed(actual) = &call.how.outcome else {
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

fn ended(answer: &Exit<Val, Val>) -> Ended<'_> {
    match answer {
        Exit::Success(value) => Ended::Returned(value),
        Exit::Failure(error) => Ended::Failed(error),
        Exit::Die(_) => Ended::Died,
    }
}

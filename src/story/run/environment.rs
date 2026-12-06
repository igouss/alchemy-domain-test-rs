//! The steps that set what the model runs in: the clock (`clock`,
//! `advance`), the vault (`shred`) and services (`provide`).

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::story::{Provider, Step, StepFailed};
use crate::time::{Timestamp, millis};
use std::any::Any;
use std::rc::Rc;

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn clock(
        &mut self,
        index: usize,
        at: &ClockAt,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let at = match at {
            ClockAt::At(at) => at.millis(),
            ClockAt::Invalid(text) => return Err(fail(format!("{text} is not a time"))),
        };
        // Once a step has run at the current time, the clock only moves forward.
        let started = self.steps[..index]
            .iter()
            .any(|earlier| !matches!(earlier, Step::Provide { .. } | Step::ProvideWith { .. }));
        let now = self.rt.borrow().now;
        if started && at < now {
            let (now, at) = (
                Timestamp::from_millis(now).to_iso(),
                Timestamp::from_millis(at).to_iso(),
            );
            return Err(
                fail(format!("the clock cannot move back, from {now} to {at}"))
                    .compared(format!("{now} or later"), at),
            );
        }
        self.rt.borrow_mut().now = at;
        // Scheduled commands that are now due fire, and their policies run.
        self.settle().await
    }

    pub(super) async fn advance(
        &mut self,
        by: &Advance,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let by = match by {
            Advance::By(by) => *by,
            Advance::Back(_) => {
                return Err(fail(format!(
                    "the clock only moves forward, not by {}",
                    by.describe()
                )));
            }
            Advance::Invalid(text) => return Err(fail(format!("{text} is not a duration"))),
        };
        {
            let mut inner = self.rt.borrow_mut();
            inner.now = inner.now.saturating_add(millis(by));
        }
        self.settle().await
    }

    pub(super) async fn shred(&self, subject: &str) -> Result<(), StepFailed> {
        self.rt.borrow_mut().vault.shred(subject);
        self.settle().await
    }

    pub(super) fn provide(&mut self, key: &ServiceKey, value: &Rc<dyn Any>) {
        self.computed.retain(|(other, _, _)| other != key);
        self.provided.insert(key.clone(), value.clone());
    }

    pub(super) fn provide_with(&mut self, service: &Name, key: &ServiceKey, make: &Provider) {
        self.computed.retain(|(other, _, _)| other != key);
        self.computed
            .push((key.clone(), service.clone(), make.clone()));
        self.provided.remove(key);
    }
}

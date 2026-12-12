//! The steps that set what the model runs in: the clock (`clock`,
//! `advance`), the vault (`shred`) and services (`provide`).

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::host::ClockMovedBack;
use crate::model::Services;
use crate::runtime::Moment;
use crate::story::{Carried, Provider, StepFailed, StepKind};
use crate::time::Timestamp;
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
        let at = at.time().map_err(fail)?;
        // Once a step has run at the current time, the clock only moves forward.
        let started = self.steps[..index].iter().any(|earlier| earlier.kind() != StepKind::Provide);
        let moved = Moment::of(at);
        if started && moved < self.rt.now() {
            let now: Timestamp = self.rt.now().into();
            let moved_back = ClockMovedBack { now, at };
            return Err(fail(moved_back.to_string())
                .compared(format!("{} or later", now.to_iso()), at.to_iso()));
        }
        self.rt.state_mut().now = moved;
        // Scheduled commands that are now due fire, and their policies run.
        self.settle().await
    }

    pub(super) async fn advance(
        &mut self,
        by: &Advance,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let by = by.forward().map_err(fail)?;
        self.rt.state_mut().advance(by);
        self.settle().await
    }

    pub(super) async fn shred(&mut self, subject: &str) -> Result<(), StepFailed> {
        self.rt.state_mut().vault.shred(subject);
        self.settle().await
    }

    pub(super) fn provide(&mut self, key: &ServiceKey, value: &Rc<dyn Any>) {
        self.computed.retain(|(other, _, _)| other != key);
        self.provided.insert(key.clone(), value.clone());
    }

    pub(super) fn provide_with(&mut self, service: &Name, key: &ServiceKey, make: &Provider) {
        self.computed.retain(|(other, _, _)| other != key);
        self.computed.push((key.clone(), service.clone(), make.clone()));
        self.provided.remove(key);
    }

    /// Carry only `carried` from now on: what a typed story's type says it carries.
    pub(super) fn carry(&mut self, name: &Name, carried: &Carried) {
        self.computed.clear();
        self.provided = match carried {
            Carried::Value { contexts, .. } => contexts.clone(),
            Carried::Computed { key, make } => {
                self.computed.push((key.clone(), name.clone(), make.clone()));
                Services::default()
            }
        };
    }
}

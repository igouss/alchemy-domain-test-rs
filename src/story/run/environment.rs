use crate::Timestamp;
use crate::dynamic::Advance;
use crate::host::HostError;
use crate::model::Services;
use crate::runtime::Moment;
use crate::story::{Carries, StepFailed, StepKind};
use crate::time::ClockAt;

use super::{Fail, StoryRun};

impl StoryRun<'_, '_> {
    pub(super) async fn clock(
        &mut self,
        index: usize,
        at: &ClockAt,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let at = at.time().map_err(|not_a_time| fail(not_a_time.to_string()))?;
        // Once a step has run at the current time, the clock only moves forward.
        let started = self.steps[..index].iter().any(|earlier| earlier.kind() != StepKind::Provide);
        let moved = Moment::of(at);
        if started && moved < self.rt.now() {
            let now: Timestamp = self.rt.now().into();
            let moved_back: HostError = HostError::ClockMovedBack { now, at };
            return Err(fail(moved_back.to_string())
                .compared(format!("{} or later", now.to_iso()), at.to_iso()));
        }
        self.rt.state_mut().now = moved;
        self.settle().await
    }

    pub(super) async fn advance(
        &mut self,
        by: &Advance,
        fail: impl Fail,
    ) -> Result<(), StepFailed> {
        let by = by.forward().map_err(|not_forward| fail(not_forward.to_string()))?;
        self.rt.state_mut().advance(by);
        self.settle().await
    }

    pub(super) async fn shred(&mut self, subject: &str) -> Result<(), StepFailed> {
        self.rt.state_mut().vault.shred(subject);
        self.settle().await
    }

    pub(super) fn carry(&mut self, carries: &Carries) {
        match carries {
            Carries::Value { contexts, .. } => self.carry_only(contexts.clone()),
            Carries::Computed => self.carry_only(Services::default()),
            Carries::Service(service) => service.carry(&mut self.provided, &mut self.computed),
        }
    }

    /// Carry only `contexts` from now on, for a step that declares none:
    /// what a typed story's type says it carries.
    fn carry_only(&mut self, contexts: Services) {
        self.computed.clear();
        self.provided = contexts;
    }
}

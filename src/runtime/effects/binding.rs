//! What only the JavaScript binding asks of a task's effects: what started a saga run.

use super::EffectsOwner;
use crate::Effects;
use crate::telemetry::SpanContext;

impl Effects {
    /// In a saga run's handler: the flow the run belongs to and the span it was started in, for a
    /// handler that observes its runs to trace it with. `None` outside a saga run.
    #[must_use]
    pub(crate) fn run_cause(&self) -> Option<(&str, Option<&SpanContext>)> {
        let EffectsOwner::Saga { cause, .. } = &self.owner else {
            return None;
        };
        Some((self.within.correlation.as_deref()?, cause.as_ref()))
    }
}

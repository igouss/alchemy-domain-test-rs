use crate::dynamic::Advance;
use crate::story::{ClientStep, ModelStep, Step};
use crate::time::ClockAt;

use super::DynStory;

impl DynStory {
    /// Move the clock to a time, or text that is not one, which fails the
    /// step saying so: later commands are stamped with it, and scheduled
    /// commands and saga sleeps that are now due fire. It only moves
    /// forward. A driver that does not control its clock fails the step.
    pub(crate) fn clock(self, at: impl Into<ClockAt>) -> Self {
        self.step(Step::Client(ClientStep::Clock { at: at.into() }))
    }

    /// Move the clock forward: back, or by something that is not a duration,
    /// fails the step. A driver that does not control its clock fails it.
    pub(crate) fn advance(self, by: impl Into<Advance>) -> Self {
        self.step(Step::Client(ClientStep::Advance { by: by.into() }))
    }

    pub(crate) fn shred(self, subject: impl Into<String>) -> Self {
        self.step(Step::Model(ModelStep::Shred { subject: subject.into(), reuse: false }))
    }

    pub(crate) fn shred_for_reuse(self, subject: impl Into<String>) -> Self {
        self.step(Step::Model(ModelStep::Shred { subject: subject.into(), reuse: true }))
    }
}

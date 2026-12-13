//! A dynamic story's steps that set what the model runs in: the clock,
//! the vault and services.

use crate::dynamic::Advance;
use crate::story::Step;
use crate::time::ClockAt;

use super::DynStory;

impl DynStory {
    /// Move the clock to a time, or text that is not one, which fails the
    /// step saying so: later commands are stamped with it, and scheduled
    /// commands and saga sleeps that are now due fire. It only moves
    /// forward. A driver that does not control its clock fails the step.
    pub(crate) fn clock(self, at: impl Into<ClockAt>) -> Self {
        self.step(Step::Clock { at: at.into() })
    }

    /// Move the clock forward: back, or by something that is not a duration,
    /// fails the step. A driver that does not control its clock fails it.
    pub(crate) fn advance(self, by: impl Into<Advance>) -> Self {
        self.step(Step::Advance { by: by.into() })
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub(crate) fn shred(self, subject: impl Into<String>) -> Self {
        self.step(Step::Shred { subject: subject.into() })
    }
}

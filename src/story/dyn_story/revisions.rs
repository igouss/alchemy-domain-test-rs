use crate::dynamic::Advance;
use crate::story::{Carried, ModelStep, Revision, Sending, Step, StreamId};
use crate::time::ClockAt;

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn revise_on(
        self,
        stream: StreamId,
        revision: Revision,
        quietly: bool,
    ) -> Self {
        self.step(Step::Model(ModelStep::Revise { stream, revision, quietly }))
    }

    pub(in crate::story) fn send_quiet(
        self,
        command: Sending,
        command_id: Option<String>,
        carried: Option<Carried>,
    ) -> Self {
        self.step(Step::Model(ModelStep::WhenQuiet { command, command_id, carried }))
    }

    pub(in crate::story) fn clock_quiet(self, at: impl Into<ClockAt>) -> Self {
        self.step(Step::Model(ModelStep::ClockQuiet { at: at.into() }))
    }

    pub(in crate::story) fn advance_quiet(self, by: impl Into<Advance>) -> Self {
        self.step(Step::Model(ModelStep::AdvanceQuiet { by: by.into() }))
    }
}

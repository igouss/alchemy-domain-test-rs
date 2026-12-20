use crate::story::{ModelStep, Revision, Step, StreamId};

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
}

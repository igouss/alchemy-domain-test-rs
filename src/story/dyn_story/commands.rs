use crate::dynamic::Val;
use crate::story::{
    Carried, ClientStep, Expected, ExpectedEvents, ModelStep, Sending, Step, StreamId,
};
use std::rc::Rc;

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn given_on(self, stream: StreamId, events: Vec<Val>) -> Self {
        self.step(Step::Model(ModelStep::Given { stream, events }))
    }

    pub(in crate::story) fn sending(
        self,
        command: Sending,
        command_id: Option<String>,
        carried: Option<Carried>,
    ) -> Self {
        let step = match (command_id, carried) {
            (None, None) => Step::Client(ClientStep::When { command, carried: None }),
            (None, Some(Carried::Value(carried))) => {
                Step::Client(ClientStep::When { command, carried: Some(carried) })
            }
            (None, Some(Carried::Computed(carried))) => {
                Step::Model(ModelStep::WhenComputed { command, carried })
            }
            (Some(command_id), carried) => {
                Step::Model(ModelStep::WhenAs { command, command_id, carried })
            }
        };
        self.step(step)
    }

    pub(in crate::story) fn then_on(self, stream: StreamId, events: Vec<Expected<Val>>) -> Self {
        self.step(Step::Model(ModelStep::Then { stream, events: Rc::new(ExpectedEvents(events)) }))
    }

    /// The last command (or query) was rejected with exactly this rejection.
    pub(crate) fn rejected(self, rejection: Val) -> Self {
        self.step(Step::Client(ClientStep::Rejected { rejection }))
    }

    /// The last command's reply.
    pub(crate) fn replied(self, reply: Val) -> Self {
        self.step(Step::Client(ClientStep::Replied { reply }))
    }
}

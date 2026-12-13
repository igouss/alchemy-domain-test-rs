//! A dynamic story's steps about commands: `given` history, `when`, `then`,
//! `rejected` and `replied`.

use crate::dynamic::Val;
use crate::runtime::{Cause, Run};
use crate::story::{Carried, Expected, ExpectedEvents, Sending, Step, StreamId, summarize_all};
use std::rc::Rc;

use super::DynStory;

impl DynStory {
    pub(in crate::story) fn given_on(self, stream: StreamId, events: Vec<Val>) -> Self {
        let shown = events.clone();
        let id = stream.stream.key().to_string();
        self.step(Step::Given {
            stream,
            shown: Rc::new(move |dialect| summarize_all(dialect, &shown, "nothing new")),
            commit: Rc::new(move |run: &Run, aggregate| {
                let mut inner = run.state_mut();
                let given = Cause::untraced("given");
                (inner.commit(&run.setup, aggregate, &id, events.clone(), &given))
                    .map_err(|unstorable| unstorable.to_string())?;
                Ok(inner.instance(aggregate, &id).map_or(0, |instance| instance.events.len()))
            }),
        })
    }

    pub(in crate::story) fn sending(
        self,
        command: Sending,
        command_id: Option<String>,
        carried: Option<Carried>,
    ) -> Self {
        self.step(Step::When { command, command_id, carried })
    }

    pub(in crate::story) fn then_on(self, stream: StreamId, events: Vec<Expected<Val>>) -> Self {
        self.step(Step::Then { stream, events: Rc::new(ExpectedEvents(events)) })
    }

    /// The last command (or query) was rejected with exactly this rejection.
    pub(crate) fn rejected(self, rejection: Val) -> Self {
        self.step(Step::Rejected { rejection })
    }

    /// The last command's reply.
    pub(crate) fn replied(self, reply: Val) -> Self {
        self.step(Step::Replied { reply })
    }
}

//! A dynamic story's steps about commands: `given` history, `when`, `then`,
//! `rejected` and `replied`.

use crate::dynamic::{StreamRef, Val};
use crate::runtime::Cause;
use crate::story::{Expected, ExpectedEvents, Sending, Step, StreamId, summarize_all};
use std::fmt::Debug;
use std::rc::Rc;

use super::DynScenario;

impl DynScenario {
    /// History: events already committed on an aggregate instance's stream.
    /// They reach views, but never trigger policies.
    pub fn given(self, stream: &StreamRef, events: impl IntoIterator<Item = Val>) -> Self {
        self.given_on(StreamId::named(stream), events.into_iter().collect())
    }

    pub(in crate::story) fn given_on(self, stream: StreamId, events: Vec<Val>) -> Self {
        let shown = events.clone();
        let id = stream.stream.key().to_string();
        self.step(Step::Given {
            stream,
            shown: Rc::new(move |dialect| {
                let events: Vec<&dyn Debug> = shown.iter().map(|e| e as &dyn Debug).collect();
                summarize_all(dialect, &events, "nothing new")
            }),
            commit: Rc::new(move |inner, aggregate| {
                inner
                    .commit(
                        aggregate,
                        &id,
                        events.clone(),
                        &Cause::untraced("given"),
                        true,
                    )
                    .map_err(|unstorable| unstorable.to_string())?;
                Ok(inner
                    .instance(aggregate, &id)
                    .map_or(0, |instance| instance.events.len()))
            }),
        })
    }

    /// Send a command, then run every policy and saga until the model
    /// settles. Its tag names it: the model's aggregate or decision that
    /// lists a command of that name decides it.
    pub fn when(self, command: Val) -> Self {
        self.sending(Sending::named(command), None)
    }

    /// [`when`](Self::when), under an id of the story's (upstream's
    /// `when(command, { commandId })`; a command the story does not name an
    /// id for is sent under `story:<step>`). Sent again under it, the
    /// command is answered its first receipt and decided no more, so nothing
    /// it caused runs again; another command under it is not applied, and is
    /// rejected with `CommandIdReused`, a rejection like any other (see
    /// [`Dialect::reused`](crate::story::Dialect::reused)).
    pub fn when_as(self, command_id: &str, command: Val) -> Self {
        self.sending(Sending::named(command), Some(command_id.to_string()))
    }

    pub(in crate::story) fn sending(self, command: Sending, command_id: Option<String>) -> Self {
        self.step(Step::When {
            command,
            command_id,
        })
    }

    /// The next events committed on an aggregate instance's stream, since
    /// the last `then` or `given` on it. Events listed one after another
    /// must commit in that order; wrap events whose order the model does not
    /// define in [`any_order`](crate::story::any_order).
    pub fn then<I>(self, stream: &StreamRef, events: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<Expected<Val>>,
    {
        self.then_on(
            StreamId::named(stream),
            events.into_iter().map(Into::into).collect(),
        )
    }

    pub(in crate::story) fn then_on(self, stream: StreamId, events: Vec<Expected<Val>>) -> Self {
        self.step(Step::Then {
            stream,
            events: Rc::new(ExpectedEvents(events)),
        })
    }

    /// Nothing new was committed on an aggregate instance's stream.
    pub fn then_nothing(self, stream: &StreamRef) -> Self {
        self.then_on(StreamId::named(stream), Vec::new())
    }

    /// The last command (or query) was rejected with exactly this rejection.
    pub fn rejected(self, rejection: Val) -> Self {
        self.step(Step::Rejected { rejection })
    }

    /// The last command's reply.
    pub fn replied(self, reply: Val) -> Self {
        self.step(Step::Replied { reply })
    }
}

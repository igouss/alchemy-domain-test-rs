//! A story by name's steps about commands: `given` history, `when` and `then`.

use crate::block::StreamRef;
use crate::dynamic::Val;
use crate::story::{DynStory, IntoExpected, Sending, StreamId};

impl DynStory {
    /// History: events already committed on an aggregate instance's stream.
    /// They reach views, but never trigger policies.
    pub(crate) fn given(self, stream: &StreamRef, events: impl IntoIterator<Item = Val>) -> Self {
        self.given_on(StreamId::named(stream), events.into_iter().collect())
    }

    /// Send a command, then run every policy and saga until the model
    /// settles. Its tag names it: the model's aggregate or decision that
    /// lists a command of that name decides it.
    pub(crate) fn when(self, command: Val) -> Self {
        self.sending(Sending::named(command), None, None)
    }

    /// [`when`](Self::when), under an id of the story's (upstream's
    /// `when(command, { commandId })`; a command the story does not name an
    /// id for is sent under `story:<step>`). Sent again under it, the
    /// command is answered its first receipt and decided no more, so nothing
    /// it caused runs again; another command under it is not applied, and is
    /// rejected with `CommandIdReused`, a rejection like any other (see
    /// [`Dialect::reused`](crate::story::Dialect::reused)).
    pub(crate) fn when_as(self, command_id: &str, command: Val) -> Self {
        self.sending(Sending::named(command), Some(command_id.to_string()), None)
    }

    /// The next events committed on an aggregate instance's stream, since
    /// the last `then` or `given` on it. Events listed one after another
    /// must commit in that order; wrap events whose order the model does not
    /// define in [`any_order`](crate::story::any_order).
    pub(crate) fn then(self, stream: &StreamRef, events: impl IntoExpected<Val>) -> Self {
        self.then_on(StreamId::named(stream), events.into_expected())
    }

    /// Nothing new was committed on an aggregate instance's stream.
    pub(crate) fn then_nothing(self, stream: &StreamRef) -> Self {
        self.then_on(StreamId::named(stream), Vec::new())
    }
}

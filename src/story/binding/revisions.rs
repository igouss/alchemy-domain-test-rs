//! A story by name's steps that revise recorded events: `rewrite` and `compact`.

use crate::block::{Name, StreamRef};
use crate::dynamic::{Key, Val};
use crate::rewrite::RewriteOptions;
use crate::story::{DynStory, RewriteStep, StreamId};

impl DynStory {
    /// Run the model's rewrite `rewrite` on an aggregate instance, with its
    /// input (upstream's `Story.rewrite`): its events and state, then every
    /// view and projection built from it, are rewritten. The story fails when
    /// the rewrite would break one of the aggregate's invariants. A `then`
    /// after it sees only events committed later.
    pub(crate) fn rewrite(self, stream: &StreamRef, rewrite: impl Into<Name>, input: Val) -> Self {
        self.rewrite_with(stream, rewrite, input, RewriteOptions::default())
    }

    /// [`rewrite`](Self::rewrite), with its options: the id it runs under
    /// (by default the step's own, `story:<step>`).
    pub(crate) fn rewrite_with(
        self,
        stream: &StreamRef,
        rewrite: impl Into<Name>,
        input: Val,
        options: RewriteOptions,
    ) -> Self {
        self.rewrite_on(RewriteStep {
            stream: StreamId::named(stream),
            key: Key::named(rewrite),
            input,
            options,
            quietly: false,
        })
    }

    /// Compact an aggregate instance now with the model's compaction
    /// `compaction` (upstream's `Story.compact`). The story fails when the
    /// roll-up would lose state. A `then` after it sees the roll-up's events.
    pub(crate) fn compact(self, stream: &StreamRef, compaction: impl Into<Name>) -> Self {
        self.compact_on(StreamId::named(stream), Key::named(compaction), false)
    }
}

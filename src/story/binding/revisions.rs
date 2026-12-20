use crate::block::{Name, StreamRef};
use crate::dynamic::{Key, Val};
use crate::rewrite::RewriteOptions;
use crate::story::{DynStory, Revision, StreamId};

impl DynStory {
    /// Run the model's rewrite `rewrite` on an aggregate instance, with its
    /// input (upstream's `Story.rewrite`): its events and state, then every
    /// view and projection built from it, are rewritten. The story fails when
    /// the rewrite would break one of the aggregate's invariants. A `then`
    /// after it sees only events committed later.
    pub(crate) fn rewrite(self, stream: &StreamRef, rewrite: impl Into<Name>, input: Val) -> Self {
        self.revise_on(
            StreamId::named(stream),
            Revision::Rewrite {
                key: Key::named(rewrite),
                input,
                options: RewriteOptions::default(),
            },
            false,
        )
    }

    /// Compact an aggregate instance now with the model's compaction
    /// `compaction` (upstream's `Story.compact`). The story fails when the
    /// roll-up would lose state. A `then` after it sees the roll-up's events.
    pub(crate) fn compact(self, stream: &StreamRef, compaction: impl Into<Name>) -> Self {
        self.revise_on(
            StreamId::named(stream),
            Revision::Compact { key: Key::named(compaction) },
            false,
        )
    }
}

use crate::dynamic::{Key, Val};
use crate::rewrite::{CompactionLossy, InvariantBroken, RewriteOptions};
use crate::runtime::RewriteFailure;
use std::fmt;

/// A story whose next step, a rewrite or a compaction, is done quietly:
/// see [`Story::quietly`](crate::Story::quietly). See [`Story`'s example](crate::Story#examples).
#[must_use = "a story goes on only with the rewrite or compaction it does quietly"]
#[derive(Debug)]
pub struct Quietly<S>(pub(in crate::story) S);

/// What a `Revise` step runs on its instance.
#[derive(Clone)]
pub(crate) enum Revision {
    Rewrite { key: Key, input: Val, options: RewriteOptions },
    Compact { key: Key },
}

/// Why a rewrite or a compaction a step runs changed nothing.
pub(crate) enum Unrevised {
    Rewrite(RewriteFailure<InvariantBroken>),
    Compact(RewriteFailure<CompactionLossy>),
}

impl fmt::Display for Unrevised {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unrevised::Rewrite(failure) => failure.fmt(f),
            Unrevised::Compact(failure) => failure.fmt(f),
        }
    }
}

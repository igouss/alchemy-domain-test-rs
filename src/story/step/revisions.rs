//! What the steps that revise recorded events hold.

use crate::rewrite::{CompactionLossy, InvariantBroken};
use crate::runtime::{RewriteFailure, Run};
use std::fmt;

/// A story whose next step, a rewrite or a compaction, is done quietly:
/// see [`Story::quietly`](crate::Story::quietly). See [`Story`'s example](crate::Story#examples).
#[must_use = "a story goes on only with the rewrite or compaction it does quietly"]
#[derive(Debug)]
pub struct Quietly<S>(pub(in crate::story) S);

/// What a `Revise` step runs on its instance.
#[derive(Clone, Copy)]
pub(crate) enum Revising {
    Rewrite,
    Compact,
}

/// Runs a rewrite or a compaction, given the step's own id (a rewrite runs
/// under it unless its options name one): why it changed nothing, when it
/// did not.
pub(in crate::story) type Revise = dyn Fn(&Run, &str) -> Result<(), Unrevised>;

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

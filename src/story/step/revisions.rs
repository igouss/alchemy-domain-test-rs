//! What the steps that revise recorded events hold.

use crate::runtime::Run;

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
pub(in crate::story) type Revise = dyn Fn(&Run, &str) -> Result<(), String>;

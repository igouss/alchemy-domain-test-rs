//! What the steps that revise recorded events hold.

use crate::runtime::Inner;

/// A story whose next step, a rewrite or a compaction, is done quietly:
/// see [`Scenario::quietly`](crate::story::Scenario::quietly).
#[must_use = "a story goes on only with the rewrite or compaction it does quietly"]
#[derive(Debug)]
pub struct Quietly<S>(pub(in crate::story) S);

/// What a `Revise` step runs on its instance.
#[derive(Clone, Copy)]
pub(in crate::story) enum Revising {
    Rewrite,
    Compact,
}

/// Runs a rewrite or a compaction, given the step's own id (a rewrite runs
/// under it unless its options name one): why it changed nothing, when it
/// did not.
pub(in crate::story) type Revise = dyn Fn(&mut Inner, &str) -> Result<(), String>;

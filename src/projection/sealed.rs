//! What the runtime reads of a projection's lists, and why no other crate
//! can implement it (the sealed-trait pattern).

use super::Batches;
use super::bound::{ProjectOn, RewriteFn};
use crate::Defect;
use crate::block::Origin;
use crate::dynamic::{ProjectionSourceSpec, StreamSpec};

/// A projection `P`'s `Sources`: each a source `P` projects.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of sources `{P}` projects",
    label = "a projection's `Sources` is a tuple",
    note = "a projection's `Sources` is a tuple of the sources it implements `Projects` for: `(Account,)`, `(Account, Emitted<Orders>)`, up to twelve, or `()`"
)]
pub trait ProjectedBy<P> {
    /// Each, in order, lowered with how `P` projects it.
    fn projected() -> Projected<P>;
}

/// A projection `P`'s `Rewrites`: each a source whose rewrites `P` follows.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of sources whose rewrites `{P}` follows",
    label = "a projection's `Rewrites` is a tuple",
    note = "a projection's `Rewrites` is a tuple of the sources it implements `Rewrites` for, each one of its `Sources`: up to twelve, or `()`"
)]
pub trait FollowedBy<P> {
    /// Each, in order, with how `P` follows its rewrites.
    fn followed() -> Followed<P>;
}

/// A projection's `Writes`: the streams it writes.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of streams",
    label = "a projection's `Writes` lists the streams it writes",
    note = "a projection's `Writes` is a tuple of streams: `(WalletCard,)`, up to twelve, or `()`"
)]
pub trait Streams {
    /// Each stream, once.
    fn streams() -> Vec<StreamSpec>;
}

/// A projection `P`'s `Batches`: `()`, or `P` itself when it is declared
/// `batches` and implements [`Batches`].
#[diagnostic::on_unimplemented(
    message = "`{P}` is declared `batches` and does not implement `Batches`",
    label = "declared `batches` here",
    note = "a projection declared `batches` implements `Batches`, whose `flush` ends each run of its inputs"
)]
pub trait Batching<P> {
    /// End a run of `P`'s inputs.
    fn flush(projection: &P) -> Result<(), Defect>;
}

impl<P> Batching<P> for () {
    fn flush(_: &P) -> Result<(), Defect> {
        Ok(())
    }
}

impl<P: Batches> Batching<P> for P {
    fn flush(projection: &P) -> Result<(), Defect> {
        projection.flush()
    }
}

/// The sources a projection `P` consumes, and how it consumes each.
pub struct Projected<P> {
    pub(super) sources: Vec<ProjectionSourceSpec>,
    pub(super) on: Vec<ProjectOn<P>>,
}

/// The sources whose rewrites a projection `P` follows (upstream's
/// `rewrite` handler), each with how it follows them.
pub struct Followed<P>(pub(super) Vec<(Origin, RewriteFn<P>)>);

impl<P> std::fmt::Debug for Projected<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Projected").field("sources", &self.sources).finish_non_exhaustive()
    }
}

impl<P> std::fmt::Debug for Followed<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let origins = self.0.iter().map(|(origin, _)| origin);
        f.debug_list().entries(origins).finish()
    }
}

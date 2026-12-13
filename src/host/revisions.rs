//! Rewrites and compactions through a host (upstream's `client.rewrite`,
//! `client.rewritten` and `client.compact`), on the runtime's own.

use crate::aggregate::Ref;
use crate::block::Block;
use crate::dynamic::{Key, Val};
use crate::message::Defect;
use crate::rewrite::{CompactReceipt, Compaction, Rewrite, RewriteOptions, RewriteReceipt};
use crate::runtime::{RewriteFailure, RewriteRun, Untaken};

use super::{Caller, Failure, Host, HostError};

/// A rewrite to run on one instance: the rewrite, the instance (its
/// aggregate and id), and its input.
pub(super) struct Rewriting<'a> {
    pub aggregate: &'a str,
    pub key: &'a Key,
    pub id: &'a str,
    pub input: &'a Val,
}

/// A compaction to run on one instance: the compaction and the instance
/// (its aggregate and id).
#[derive(Clone, Copy)]
pub(super) struct Compacting<'a> {
    pub aggregate: &'a str,
    pub key: &'a Key,
    pub id: &'a str,
}

impl Host {
    /// Run a rewrite on one instance, under an id the host derives: its
    /// events and state, then every view and projection built from it, are
    /// rewritten before it returns.
    ///
    /// # Errors
    /// The state it would leave breaks one of the aggregate's invariants
    /// (nothing changed), or why it could not run.
    pub fn rewrite<R: Rewrite>(
        &self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
    ) -> Result<RewriteReceipt, HostError> {
        self.rewrite_with(instance, rewrite, RewriteOptions::default(), &Caller::default())
    }

    /// [`rewrite`](Self::rewrite), with its options (the id it runs under:
    /// a run under an id its instance has seen changes nothing and returns
    /// the first receipt), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`rewrite`](Self::rewrite).
    pub fn rewrite_with<R: Rewrite>(
        &self,
        instance: &Ref<R::Aggregate>,
        rewrite: R,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, HostError> {
        let rewriting = Rewriting {
            aggregate: <R::Aggregate as Block>::NAME,
            key: &Key::of::<R>(R::NAME),
            id: instance.id(),
            input: &Val::new(rewrite),
        };
        self.rewrite_keyed(&rewriting, options, caller)
    }

    /// Whether everything built from a rewritten instance reflects the
    /// rewrite (upstream's `client.rewritten`). On this runtime a rewrite's
    /// views and projections take its revisions as it runs, so this answers
    /// at once: it has, unless no run under the receipt's id ran on its
    /// instance or something failed taking them (where upstream would wait
    /// and time out).
    ///
    /// # Errors
    /// Why it does not.
    pub fn rewritten(&self, receipt: &RewriteReceipt) -> Result<(), HostError> {
        let rewritten = self.rt.state_mut().rewritten(receipt);
        rewritten.map_err(|untaken| match untaken {
            Untaken::NeverRan => HostError::NeverRan {
                stream: receipt.stream.clone(),
                rewrite_id: receipt.rewrite_id.clone(),
            },
            Untaken::Failed(failures) => HostError::Untaken {
                stream: receipt.stream.clone(),
                rewrite_id: receipt.rewrite_id.clone(),
                failures: failures.into_iter().map(Failure).collect(),
            },
        })
    }

    /// Compact one instance now with the model's compaction `C`: commit its
    /// roll-up, archive what it replaces and remove it.
    ///
    /// # Errors
    /// Folding the roll-up does not give the state back (nothing changed),
    /// or why it could not run.
    pub fn compact<C: Compaction>(
        &self,
        instance: &Ref<C::Aggregate>,
        compaction: C,
    ) -> Result<CompactReceipt, HostError> {
        self.compact_with(instance, compaction, &Caller::default())
    }

    /// [`compact`](Self::compact), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`compact`](Self::compact).
    pub fn compact_with<C: Compaction>(
        &self,
        instance: &Ref<C::Aggregate>,
        _: C,
        caller: &Caller,
    ) -> Result<CompactReceipt, HostError> {
        let compacting = Compacting {
            aggregate: <C::Aggregate as Block>::NAME,
            key: &Key::of::<C>(C::NAME),
            id: instance.id(),
        };
        self.compact_keyed(&compacting, caller)
    }

    /// Run a rewrite, under its options' id or one the host derives.
    pub(super) fn rewrite_keyed(
        &self,
        rewriting: &Rewriting<'_>,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, HostError> {
        self.halted()?;
        let rewrite_id = options.rewrite_id.unwrap_or_else(|| self.next_id());
        let run = RewriteRun {
            aggregate: rewriting.aggregate,
            key: rewriting.key,
            id: rewriting.id,
            input: rewriting.input,
            rewrite_id: &rewrite_id,
        };
        let parent = self.parent_of(caller.parent.as_ref());
        let rewritten = (self.rt.state_mut()).rewrite(&self.rt.setup, &run, parent.as_ref());
        rewritten.map_err(|failure| match failure {
            RewriteFailure::Refused(broken) => HostError::InvariantBroken(broken),
            RewriteFailure::Faulted(fault) => HostError::Faulted(fault),
            RewriteFailure::Died(defect) => HostError::Defect(defect),
            defect => HostError::Defect(Defect::new(defect.to_string())),
        })
    }

    pub(super) fn compact_keyed(
        &self,
        compacting: &Compacting<'_>,
        caller: &Caller,
    ) -> Result<CompactReceipt, HostError> {
        self.halted()?;
        let parent = self.parent_of(caller.parent.as_ref());
        let Compacting { aggregate, key, id } = *compacting;
        let compacted =
            (self.rt.state_mut()).compact(&self.rt.setup, aggregate, key, id, parent.as_ref());
        compacted.map_err(|failure| match failure {
            RewriteFailure::Refused(lossy) => HostError::Lossy(lossy),
            RewriteFailure::Faulted(fault) => HostError::Faulted(fault),
            defect => HostError::Defect(Defect::new(defect.to_string())),
        })
    }
}

//! Rewrites and compactions through a host (upstream's `client.rewrite`,
//! `client.rewritten` and `client.compact`), on the runtime's own.

use crate::aggregate::{Aggregate, Ref};
use crate::dynamic::{Key, Val};
use crate::message::Defect;
use crate::rewrite::{CompactReceipt, Compaction, Rewrite, RewriteOptions, RewriteReceipt};
use crate::runtime::{RewriteFailure, RewriteRun, Untaken};

use super::{Caller, CompactError, Failure, Host, NotRewritten, RewriteError};

/// A rewrite to run on one instance: the rewrite (its name, and the key the
/// model finds it by), the instance (its aggregate and id), and its input.
pub(super) struct Rewriting<'a> {
    pub aggregate: &'a str,
    pub name: &'a str,
    pub key: &'a Key,
    pub id: &'a str,
    pub input: &'a Val,
}

/// A compaction to run on one instance: the compaction (its name, and the
/// key the model finds it by) and the instance (its aggregate and id).
#[derive(Clone, Copy)]
pub(super) struct Compacting<'a> {
    pub aggregate: &'a str,
    pub name: &'a str,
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
    ) -> Result<RewriteReceipt, RewriteError> {
        self.rewrite_with(
            instance,
            rewrite,
            RewriteOptions::default(),
            &Caller::default(),
        )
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
    ) -> Result<RewriteReceipt, RewriteError> {
        let rewriting = Rewriting {
            aggregate: <R::Aggregate as Aggregate>::NAME,
            name: R::NAME,
            key: &Key::of::<R>(),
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
    pub fn rewritten(&self, receipt: &RewriteReceipt) -> Result<(), NotRewritten> {
        let rewritten = self.shared().borrow_mut().rewritten(receipt);
        rewritten.map_err(|untaken| match untaken {
            Untaken::NeverRan => NotRewritten::NeverRan {
                stream: receipt.stream.clone(),
                rewrite_id: receipt.rewrite_id.clone(),
            },
            Untaken::Failed(failures) => NotRewritten::Untaken {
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
    ) -> Result<CompactReceipt, CompactError> {
        self.compact_with::<C>(instance, &Caller::default())
    }

    /// [`compact`](Self::compact), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`compact`](Self::compact).
    pub fn compact_with<C: Compaction>(
        &self,
        instance: &Ref<C::Aggregate>,
        caller: &Caller,
    ) -> Result<CompactReceipt, CompactError> {
        let compacting = Compacting {
            aggregate: <C::Aggregate as Aggregate>::NAME,
            name: C::NAME,
            key: &Key::of::<C>(),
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
    ) -> Result<RewriteReceipt, RewriteError> {
        self.halted().map_err(RewriteError::Faulted)?;
        let rewrite_id = options.rewrite_id.unwrap_or_else(|| self.next_id());
        let run = RewriteRun {
            aggregate: rewriting.aggregate,
            name: rewriting.name,
            key: rewriting.key,
            id: rewriting.id,
            input: rewriting.input,
            rewrite_id: &rewrite_id,
        };
        let parent = self.parent_of(caller);
        let rewritten = self.shared().borrow_mut().rewrite(&run, parent.as_ref());
        rewritten.map_err(|failure| match failure {
            RewriteFailure::Refused(broken) => RewriteError::InvariantBroken(broken),
            RewriteFailure::Faulted(fault) => RewriteError::Faulted(fault),
            RewriteFailure::Died(defect) => RewriteError::Defect(defect),
            defect => RewriteError::Defect(Defect::new(defect.to_string())),
        })
    }

    /// Run a compaction.
    pub(super) fn compact_keyed(
        &self,
        compacting: &Compacting<'_>,
        caller: &Caller,
    ) -> Result<CompactReceipt, CompactError> {
        self.halted().map_err(CompactError::Faulted)?;
        let parent = self.parent_of(caller);
        let Compacting {
            aggregate,
            name,
            key,
            id,
        } = *compacting;
        let compacted =
            self.shared()
                .borrow_mut()
                .compact(aggregate, name, key, id, parent.as_ref());
        compacted.map_err(|failure| match failure {
            RewriteFailure::Refused(lossy) => CompactError::Lossy(lossy),
            RewriteFailure::Faulted(fault) => CompactError::Faulted(fault),
            defect => CompactError::Defect(Defect::new(defect.to_string())),
        })
    }
}

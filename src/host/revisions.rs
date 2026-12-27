//! Rewrites and compactions through a host (upstream's `client.rewrite`,
//! `client.rewritten` and `client.compact`), on the runtime's own.

use crate::Defect;
use crate::aggregate::Ref;
use crate::block::StreamRef;
use crate::dynamic::{Key, Val};
use crate::rewrite::{CompactReceipt, Compaction, Rewrite, RewriteOptions, RewriteReceipt};
use crate::runtime::{RewriteFailure, RewriteRun, Untaken};
use std::borrow::Borrow;

use super::{Caller, Failure, Host, HostError};

pub(super) struct Rewriting<'a> {
    pub stream: &'a StreamRef,
    pub key: &'a Key,
    pub input: &'a Val,
}

#[derive(Clone, Copy)]
pub(super) struct Compacting<'a> {
    pub stream: &'a StreamRef,
    pub key: &'a Key,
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
        instance: impl Borrow<Ref<R::Aggregate>>,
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
        instance: impl Borrow<Ref<R::Aggregate>>,
        rewrite: R,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, HostError> {
        let stream = instance.borrow().stream();
        let rewriting =
            Rewriting { stream: &stream, key: &Key::of::<R>(), input: &Val::new(rewrite) };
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
        let rewritten = self.rt.state().rewritten(&self.rt, receipt);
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
        instance: impl Borrow<Ref<C::Aggregate>>,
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
        instance: impl Borrow<Ref<C::Aggregate>>,
        _: C,
        caller: &Caller,
    ) -> Result<CompactReceipt, HostError> {
        let stream = instance.borrow().stream();
        let compacting = Compacting { stream: &stream, key: &Key::of::<C>() };
        self.compact_keyed(&compacting, caller)
    }

    /// Shred a subject's key in the host's vault (upstream's `vault.shred`):
    /// nothing sealed for them opens afterwards, nothing new is sealed for
    /// them, and no stored event changes.
    ///
    /// # Errors
    /// The host halted after a callback fault.
    pub fn shred(&self, subject: &str) -> Result<(), HostError> {
        self.halted()?;
        self.rt.state_mut().vault.shred(subject);
        Ok(())
    }

    /// Shred a subject's key and allow sealing for them again under a new key
    /// generation (upstream's `vault.shred(subject, { reuse: true })`): what
    /// was sealed before stays unreadable.
    ///
    /// # Errors
    /// The host halted after a callback fault.
    pub fn shred_for_reuse(&self, subject: &str) -> Result<(), HostError> {
        self.halted()?;
        self.rt.state_mut().vault.shred_for_reuse(subject);
        Ok(())
    }

    pub(super) fn rewrite_keyed(
        &self,
        rewriting: &Rewriting<'_>,
        options: RewriteOptions,
        caller: &Caller,
    ) -> Result<RewriteReceipt, HostError> {
        self.halted()?;
        let rewrite_id = options.rewrite_id.unwrap_or_else(|| self.next_id());
        let run = RewriteRun {
            stream: rewriting.stream,
            key: rewriting.key,
            input: rewriting.input,
            rewrite_id: &rewrite_id,
        };
        let parent = self.parent_of(caller.parent.as_ref());
        let rewritten = (self.rt.state_mut()).rewrite(&self.rt, &run, parent.as_ref());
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
        let Compacting { stream, key } = *compacting;
        let compacted = (self.rt.state_mut()).compact(&self.rt, stream, key, parent.as_ref());
        compacted.map_err(|failure| match failure {
            RewriteFailure::Refused(lossy) => HostError::Lossy(lossy),
            RewriteFailure::Faulted(fault) => HostError::Faulted(fault),
            defect => HostError::Defect(Defect::new(defect.to_string())),
        })
    }
}

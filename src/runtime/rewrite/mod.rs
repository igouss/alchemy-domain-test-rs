//! Rewrites and compactions on the in-memory host, as InMemory.ts runs them:
//! a rewrite changes an instance's stored events and state, then replays the
//! journal to rebuild every view and hands each projection the inputs that
//! changed; a compaction commits a roll-up and removes what it replaces.

mod compact;
mod revise;

use crate::Defect;
use crate::Envelope;
use crate::block::{Name, StreamRef};
use crate::definition::BlockKind;
use crate::dynamic::{AggregateSpec, Fault, Key, Listing, Unstorable, Val};
use crate::rewrite::{InvariantBroken, RewriteReceipt, Unlisted};
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};

use super::{Failure, Inner, Instance, Recorded, Resource, Run};
use crate::model::ModelDef;

/// Why a rewrite or a compaction changed nothing: refused (the caller is
/// told why), or a defect.
pub(crate) enum RewriteFailure<E> {
    Refused(E),
    Unlisted(Unlisted),
    /// A compaction's `archive` failed.
    Archive(Name, Defect),
    /// A replacement or a roll-up holds an event the aggregate does not
    /// store: one it does not declare, or one that holds a value still plain.
    Unstorable(Unstorable),
    /// Its handler died on an event (upstream's `InvalidRewrite`).
    Died(Defect),
    /// A host callback's fault, which halts the run.
    Faulted(Fault),
}

/// As a failed story reports it, and a died run's defect (all but `Refused`).
impl<E: std::fmt::Display> std::fmt::Display for RewriteFailure<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RewriteFailure::Refused(refusal) => refusal.fmt(f),
            RewriteFailure::Unlisted(unlisted) => unlisted.fmt(f),
            RewriteFailure::Archive(name, defect) => write!(f, "{name} failed: {defect}"),
            RewriteFailure::Unstorable(unstorable) => unstorable.fmt(f),
            RewriteFailure::Died(defect) => defect.fmt(f),
            RewriteFailure::Faulted(fault) => fault.halting().fmt(f),
        }
    }
}

/// A rewrite run, by its instance and the id it ran under.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RanRewrite {
    pub stream: StreamRef,
    pub rewrite_id: String,
}

/// A rewrite run as the runtime keeps it: its receipt, and what failed as
/// its revisions were taken (upstream's rewrite status, InMemory.ts).
pub(crate) struct RewriteRecord {
    pub receipt: RewriteReceipt,
    pub untaken: Vec<Failure>,
}

/// Why a rewrite's revisions are not all taken.
pub(crate) enum Untaken {
    /// No run under its id ran on its instance.
    NeverRan,
    /// A view or a projection failed taking them.
    Failed(Vec<Failure>),
}

/// A rewrite run on one instance; a second run under `rewrite_id` changes
/// nothing.
pub(crate) struct RewriteRun<'a> {
    pub stream: &'a StreamRef,
    pub key: &'a Key,
    pub input: &'a Val,
    pub rewrite_id: &'a str,
}

/// What a rewrite does with one stored event: keep it, replace it, or remove it (`None`).
type Decide<'a> = dyn Fn(&Val, &Envelope<'_>) -> Result<Option<Val>, Refold> + 'a;

/// Why a rewrite stopped refolding an instance: a host callback's fault,
/// or a replacement its aggregate does not store.
enum Refold {
    Faulted(Fault),
    Unstorable(Unstorable),
    Died(Defect),
}

impl From<Fault> for Refold {
    fn from(fault: Fault) -> Refold {
        Refold::Faulted(fault)
    }
}

/// Note a host callback's fault, as the failure of a rewrite or a compaction.
fn faulted<E>(rt: &Run, fault: Fault) -> RewriteFailure<E> {
    rt.fault(fault.clone());
    RewriteFailure::Faulted(fault)
}

impl Inner {
    /// Run a rewrite on one instance: its receipt, the receipt of the run
    /// with its id before, or why nothing changed. What the run holds is
    /// handed over first. In a client's span (upstream's `Domain.rewrite`,
    /// Model.ts), in `parent`.
    pub(crate) fn rewrite(
        &mut self,
        rt: &Run,
        run: &RewriteRun<'_>,
        parent: Option<&SpanContext>,
    ) -> Result<RewriteReceipt, RewriteFailure<InvariantBroken>> {
        self.hand_over(rt);
        let &RewriteRun { stream, key, rewrite_id, .. } = run;
        let aggregate = stream.origin().name();
        let id = stream.key();
        let telemetry = &rt.setup.telemetry;
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Rewrite { aggregate: aggregate.clone(), rewrite: key.name().clone() },
            kind: SpanKind::Client,
            parent: parent.cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), aggregate.to_cow().into()),
                (DomainAttribute::Id.into(), id.into()),
                (DomainAttribute::RewriteId.into(), rewrite_id.into()),
            ],
            at: rt.now(),
        });
        let rewritten = self.rewrite_on(rt, run);
        telemetry.end(span.as_ref(), rt.now(), || failed(rewritten.as_ref().err()));
        rewritten
    }

    fn rewrite_on(
        &mut self,
        rt: &Run,
        run: &RewriteRun<'_>,
    ) -> Result<RewriteReceipt, RewriteFailure<InvariantBroken>> {
        let &RewriteRun { stream, key, input, rewrite_id } = run;
        let aggregate = stream.origin().name();
        let id = stream.key();
        let model = &rt.setup.model;
        let listings = model.rewrites.iter().map(|spec| &spec.listing);
        let (listed, a) = listed(model, BlockKind::Rewrite, listings, aggregate, key)?;
        let spec = &model.rewrites[listed];
        let aggregate_spec = &model.aggregates[a];
        let stream = StreamRef::aggregate(aggregate_spec.name.clone(), id);
        let ran = RanRewrite { stream: stream.clone(), rewrite_id: rewrite_id.to_string() };
        if let Some(seen) = self.rewrites.get(&ran) {
            return Ok(seen.receipt.clone());
        }
        // What fails as its revisions are taken: none did, when `rewritten` asks.
        let failed_before = self.failures.len();
        let receipt = |changed| RewriteReceipt {
            stream: stream.clone(),
            rewrite_id: rewrite_id.to_string(),
            changed,
        };
        // An instance that never recorded anything has nothing to rewrite.
        let Some(at) = self.index[a].get(id).copied() else {
            return Ok(self.ran(ran, receipt(0), failed_before));
        };
        let deletes = spec.deletes.as_ref().is_some_and(|deletes| deletes(input));
        let decide = |event: &Val, envelope: &Envelope<'_>| -> Result<Option<Val>, Refold> {
            if deletes {
                return Ok(None);
            }
            let Some(event_rewrite) =
                spec.event.as_ref().filter(|rewrite| rewrite.changes.holds(event.tag()))
            else {
                return Ok(Some(event.clone()));
            };
            let next = (event_rewrite.apply)(input, event, envelope)?.map_err(Refold::Died)?;
            // What it stores is one of the aggregate's events, sealed,
            // before anything folds it (upstream's Kernel checks a
            // replacement so).
            if let Some(next) = &next {
                aggregate_spec.stores(std::slice::from_ref(next)).map_err(Refold::Unstorable)?;
            }
            Ok(next)
        };
        let rewritten = rewritten(aggregate_spec, &self.streams[at], &decide)
            .and_then(|kept| Ok((kept, self.rewritten_copies(&stream, &decide)?)));
        let ((kept, changed, mut state), copies) = match rewritten {
            Ok(rewritten) => rewritten,
            Err(Refold::Faulted(fault)) => return Err(faulted(rt, fault)),
            Err(Refold::Unstorable(unstorable)) => {
                return Err(RewriteFailure::Unstorable(unstorable));
            }
            Err(Refold::Died(defect)) => return Err(RewriteFailure::Died(defect)),
        };
        if deletes {
            state = aggregate_spec.initial.clone();
        }
        if changed == 0 && copies.is_empty() {
            return Ok(self.ran(ran, receipt(0), failed_before));
        }
        if !deletes {
            for invariant in &aggregate_spec.invariants {
                match (invariant.holds)(&state) {
                    Ok(true) => {}
                    Ok(false) => {
                        return Err(RewriteFailure::Refused(InvariantBroken {
                            stream,
                            rewrite: key.name().clone(),
                            invariant: invariant.name.clone(),
                        }));
                    }
                    Err(fault) => return Err(faulted(rt, fault)),
                }
            }
        }
        let instance = &mut self.streams[at];
        instance.state = state;
        instance.events = kept;
        if deletes {
            // What it kept of the commands it accepted and scheduled goes with it.
            self.streams[at].receipts.clear();
            self.schedules.retain(|armed, _| armed.stream != stream);
        }
        self.apply_copies(copies);
        self.rebuild(rt);
        rt.write_access(Resource::Stream(stream.clone()));
        Ok(self.ran(ran, receipt(changed), failed_before))
    }

    /// Keep a rewrite run by its id on its instance, with what failed as
    /// its revisions were taken (the failures from `failed_before` on): its
    /// receipt, which a run under its id again returns.
    fn ran(
        &mut self,
        ran: RanRewrite,
        receipt: RewriteReceipt,
        failed_before: usize,
    ) -> RewriteReceipt {
        let untaken = self.failures[failed_before..].to_vec();
        self.rewrites.insert(ran, RewriteRecord { receipt: receipt.clone(), untaken });
        receipt
    }

    /// Whether everything built from a rewritten instance reflects the
    /// rewrite (upstream's `client.rewritten`): on this runtime a rewrite's
    /// revisions are taken as it runs, so it has, unless no run under the
    /// receipt's id ran on its instance or something failed taking them.
    ///
    /// # Errors
    /// Why it does not, naming the failures.
    pub(crate) fn rewritten(&self, rt: &Run, receipt: &RewriteReceipt) -> Result<(), Untaken> {
        rt.read_access(Resource::Stream(receipt.stream.clone()));
        let ran =
            RanRewrite { stream: receipt.stream.clone(), rewrite_id: receipt.rewrite_id.clone() };
        match self.rewrites.get(&ran) {
            None => Err(Untaken::NeverRan),
            Some(record) if record.untaken.is_empty() => Ok(()),
            Some(record) => Err(Untaken::Failed(record.untaken.clone())),
        }
    }

    /// What views and projections were given of a stream (a compaction's
    /// removed events too) that a rewrite changes: by journal index, the
    /// event now, or `None` for one it removes.
    fn rewritten_copies(
        &self,
        stream: &StreamRef,
        decide: &Decide<'_>,
    ) -> Result<Vec<(usize, Option<Val>)>, Refold> {
        let Some(journal) = &self.journal else {
            return Ok(Vec::new());
        };
        let mut copies = Vec::new();
        for (index, delivery) in journal.deliveries.iter().enumerate() {
            if delivery.source != *stream {
                continue;
            }
            let envelope = Envelope::new(
                delivery.source.key(),
                &delivery.stream,
                delivery.seq,
                delivery.at,
                &delivery.cause.command_id,
                &delivery.cause.correlation_id,
            );
            match decide(&delivery.event, &envelope)? {
                None => copies.push((index, None)),
                Some(next) if next != delivery.event => copies.push((index, Some(next))),
                Some(_) => {}
            }
        }
        Ok(copies)
    }

    fn apply_copies(&mut self, copies: Vec<(usize, Option<Val>)>) {
        if copies.is_empty() {
            return;
        }
        let Some(journal) = &mut self.journal else {
            return;
        };
        let mut edits = copies.into_iter().peekable();
        let mut index = 0;
        journal.deliveries.retain_mut(|delivery| {
            let current = index;
            index += 1;
            if let Some((_, next)) = edits.next_if(|(at, _)| *at == current) {
                match next {
                    None => false,
                    Some(event) => {
                        delivery.event = event;
                        true
                    }
                }
            } else {
                true
            }
        });
    }

    /// Rebuild every view by replaying the journal, then hand each projection
    /// the inputs that changed: upstream's revisions, all at once, taken
    /// before the rewrite returns.
    fn rebuild(&mut self, rt: &Run) {
        let candidates = self.replay(rt);
        self.revise(rt, candidates);
        self.hand_over(rt);
    }
}

/// Where the model lists the rewrite or compaction `key` (a `block`, one of
/// `listings`) for the aggregate `aggregate`: its place among `listings`,
/// and its aggregate's among the model's aggregates.
pub(super) fn listed<'a, E>(
    model: &ModelDef,
    block: BlockKind,
    listings: impl Iterator<Item = &'a Listing>,
    aggregate: &str,
    key: &Key,
) -> Result<(usize, usize), RewriteFailure<E>> {
    let unlisted = || {
        RewriteFailure::Unlisted(Unlisted {
            model: model.name.clone(),
            block,
            name: key.name().clone(),
            aggregate: Name::new(aggregate),
        })
    };
    let (listed, listing) = (listings.enumerate())
        .find(|(_, listing)| listing.block == *key && *listing.aggregate.name() == *aggregate)
        .ok_or_else(unlisted)?;
    let a = model.aggregate_of(&listing.aggregate).map_err(|_| unlisted())?;
    Ok((listed, a))
}

/// How a rewrite's or a compaction's span ends: refused, it failed with
/// the refusal; any other failure is a defect.
fn failed<E: std::fmt::Display>(failure: Option<&RewriteFailure<E>>) -> SpanExit {
    match failure {
        None => SpanExit::Success,
        Some(RewriteFailure::Refused(refusal)) => SpanExit::Failure(refusal.to_string()),
        Some(defect) => SpanExit::Defect(defect.to_string()),
    }
}

/// An instance's stored events as a rewrite leaves them; how many it changed
/// or removed; and the state they fold to.
fn rewritten(
    spec: &AggregateSpec,
    instance: &Instance,
    decide: &Decide<'_>,
) -> Result<(Vec<Recorded>, u64, Val), Refold> {
    let mut kept = Vec::new();
    let mut changed = 0;
    let mut state = spec.initial.clone();
    for recorded in &instance.events {
        let envelope = recorded.envelope(instance.id(), &instance.stream);
        match decide(&recorded.event, &envelope)? {
            None => changed += 1,
            Some(next) => {
                if next != recorded.event {
                    changed += 1;
                }
                (spec.evolve)(&mut state, &next, &envelope)?;
                kept.push(Recorded { event: next, ..recorded.clone() });
            }
        }
    }
    Ok((kept, changed, state))
}

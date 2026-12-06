//! Rewrites and compactions on the in-memory host, as InMemory.ts runs them:
//! a rewrite changes an instance's stored events and state, then replays the
//! journal to rebuild every view and hands each projection the inputs that
//! changed; a compaction commits a roll-up and removes what it replaces.

mod compact;
mod revise;

use crate::aggregate::Envelope;
use crate::dynamic::{AggregateSpec, Fault, Key, Listing, Name, StreamRef, Unstorable, Val};
use crate::message::Defect;
use crate::rewrite::{Block, InvariantBroken, RewriteReceipt, Unlisted};
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};
use crate::time::Timestamp;

use super::{Failure, Inner, Instance, Recorded, Resource};

/// Why a rewrite or a compaction changed nothing: refused (the caller is
/// told why), or a defect.
pub(crate) enum RewriteFailure<E> {
    Refused(E),
    /// The model does not list it.
    Unlisted(Unlisted),
    /// A compaction's `archive` failed: the compaction's name, and its defect.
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

/// A rewrite run on one instance: the rewrite (its name, and the key the
/// model finds it by), the instance (its aggregate and id), the input it is
/// given, and the id the run goes by (a second run under it changes nothing).
pub(crate) struct RewriteRun<'a> {
    pub aggregate: &'a str,
    pub name: &'a str,
    pub key: &'a Key,
    pub id: &'a str,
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

impl Inner {
    /// Note a host callback's fault, as the failure of a rewrite or a compaction.
    fn faulted<E>(&mut self, fault: Fault) -> RewriteFailure<E> {
        self.fault(fault.clone());
        RewriteFailure::Faulted(fault)
    }

    /// Run a rewrite on one instance: its receipt, the receipt of the run
    /// with its id before, or why nothing changed. In a client's span
    /// (upstream's `Domain.rewrite`, Model.ts), in `parent`.
    pub(crate) fn rewrite(
        &mut self,
        run: &RewriteRun<'_>,
        parent: Option<&SpanContext>,
    ) -> Result<RewriteReceipt, RewriteFailure<InvariantBroken>> {
        let &RewriteRun {
            aggregate,
            name,
            id,
            rewrite_id,
            ..
        } = run;
        let telemetry = self.telemetry.clone();
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Rewrite {
                aggregate: Name::new(aggregate),
                rewrite: Name::new(name),
            },
            kind: SpanKind::Client,
            parent: parent.cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Aggregate.into(), aggregate.into()),
                (DomainAttribute::Id.into(), id.into()),
                (DomainAttribute::RewriteId.into(), rewrite_id.into()),
            ],
            at: Timestamp::from_millis(self.now),
        });
        let rewritten = self.rewrite_on(run);
        let now = Timestamp::from_millis(self.now);
        telemetry.end(span.as_ref(), now, || failed(rewritten.as_ref().err()));
        rewritten
    }

    /// Where the model lists a rewrite or a compaction (a `block`, one of
    /// `listings`) of this name and key for the aggregate `aggregate`: its place
    /// among `listings`, and its aggregate's among the model's aggregates.
    pub(super) fn listed<'a, E>(
        &self,
        block: Block,
        listings: impl Iterator<Item = &'a Listing>,
        name: &str,
        aggregate: &str,
        key: &Key,
    ) -> Result<(usize, usize), RewriteFailure<E>> {
        let unlisted = || {
            RewriteFailure::Unlisted(Unlisted {
                model: self.model.name.clone(),
                block,
                name: name.to_string(),
                aggregate: aggregate.to_string(),
            })
        };
        let (listed, listing) = (listings.enumerate())
            .find(|(_, listing)| {
                listing.name == name
                    && listing.aggregate == aggregate
                    && key.finds(&listing.name, listing.ty)
            })
            .ok_or_else(unlisted)?;
        let a = (self
            .model
            .aggregate_of(&listing.aggregate, &listing.aggregate_key()))
        .map_err(|_| unlisted())?;
        Ok((listed, a))
    }

    /// Run a rewrite: see [`rewrite`](Self::rewrite).
    fn rewrite_on(
        &mut self,
        run: &RewriteRun<'_>,
    ) -> Result<RewriteReceipt, RewriteFailure<InvariantBroken>> {
        let &RewriteRun {
            aggregate,
            name,
            id,
            input,
            rewrite_id,
            ..
        } = run;
        let listings = self.model.rewrites.iter().map(|spec| &spec.listing);
        let (listed, a) =
            self.listed(Block::Rewrite, listings, run.name, run.aggregate, run.key)?;
        let model = self.model.clone();
        let spec = &model.rewrites[listed];
        let aggregate_spec = &model.aggregates[a];
        let stream = StreamRef::aggregate(aggregate_spec.name.clone(), id);
        let ran = RanRewrite {
            stream: stream.clone(),
            rewrite_id: rewrite_id.to_string(),
        };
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
            // An event it does not change, it keeps.
            let Some(change) = spec
                .event
                .as_ref()
                .filter(|_| spec.changes.holds(event.tag()))
            else {
                return Ok(Some(event.clone()));
            };
            let next = change(input, event, envelope)?.map_err(Refold::Died)?;
            // What it stores is one of the aggregate's events, sealed,
            // before anything folds it (upstream's Kernel checks a
            // replacement so).
            if let Some(next) = &next {
                aggregate_spec
                    .stores(std::slice::from_ref(next))
                    .map_err(Refold::Unstorable)?;
            }
            Ok(next)
        };
        let rewritten = rewritten(aggregate_spec, &self.streams[at], &decide)
            .and_then(|kept| Ok((kept, self.rewritten_copies(&stream, &decide)?)));
        let ((kept, changed, mut state), copies) = match rewritten {
            Ok(rewritten) => rewritten,
            Err(Refold::Faulted(fault)) => return Err(self.faulted(fault)),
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
                            aggregate: aggregate.to_string(),
                            id: id.to_string(),
                            rewrite: name.to_string(),
                            invariant: invariant.name.to_string(),
                        }));
                    }
                    Err(fault) => return Err(self.faulted(fault)),
                }
            }
        }
        let instance = &mut self.streams[at];
        instance.state = state;
        instance.events = kept;
        if deletes {
            // What it kept of the commands it accepted and scheduled goes with it.
            self.streams[at].receipts.clear();
            self.armed.retain(|armed, _| armed.stream != stream);
            self.scheduled
                .retain(|scheduled| scheduled.armed.stream != stream);
        }
        self.apply_copies(copies);
        self.rebuild();
        self.polling.access.write(Resource::Stream(stream.clone()));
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
        self.rewrites.insert(
            ran,
            RewriteRecord {
                receipt: receipt.clone(),
                untaken,
            },
        );
        receipt
    }

    /// Whether everything built from a rewritten instance reflects the
    /// rewrite (upstream's `client.rewritten`): on this runtime a rewrite's
    /// revisions are taken as it runs, so it has, unless no run under the
    /// receipt's id ran on its instance or something failed taking them.
    ///
    /// # Errors
    /// Why it does not, naming the failures.
    pub(crate) fn rewritten(&mut self, receipt: &RewriteReceipt) -> Result<(), Untaken> {
        self.polling
            .access
            .read(Resource::Stream(receipt.stream.clone()));
        let ran = RanRewrite {
            stream: receipt.stream.clone(),
            rewrite_id: receipt.rewrite_id.clone(),
        };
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
        let mut copies = Vec::new();
        for (index, delivery) in self.journal.iter().enumerate() {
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

    /// Change the journal's copies as a rewrite changed the events.
    fn apply_copies(&mut self, copies: Vec<(usize, Option<Val>)>) {
        for (index, next) in copies.into_iter().rev() {
            match next {
                None => {
                    self.journal.remove(index);
                }
                Some(event) => self.journal[index].event = event,
            }
        }
    }

    /// Rebuild every view by replaying the journal, then hand each projection
    /// the inputs that changed: upstream's revisions, all at once.
    fn rebuild(&mut self) {
        let candidates = self.replay();
        self.revise(candidates);
    }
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
                kept.push(Recorded {
                    event: next,
                    ..recorded.clone()
                });
            }
        }
    }
    Ok((kept, changed, state))
}

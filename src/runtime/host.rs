//! A run's state: the instances and their events, what its tasks wait
//! for, and what it kept.

use crate::Envelope;
use crate::aggregate::Commit;
use crate::block::{Name, StreamRef};
use crate::dynamic::{Fault, Val};
use crate::stream::{EntryLog, EntryMeta};
use crate::telemetry::SpanContext;
use crate::vault::Vault;
use crate::verify::RuleId;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use super::{
    Access, Armed, Call, Death, Delivery, EmittedLog, Failure, Logged, Moment, Note, Ran,
    RanRewrite, RewriteRecord, RunKey, RunStatus, ScheduleKey, Scheduled, SignalKey, Task, Views,
    Waiting,
};

/// One aggregate instance: its events and state.
pub(crate) struct Instance {
    /// Its aggregate's place in the model.
    pub aggregate: usize,
    /// Its stream: its aggregate's name and its id.
    pub source: StreamRef,
    /// Its stream as reports and envelopes name it, `Aggregate/id`.
    pub stream: Rc<str>,
    pub state: Val,
    /// The events it holds, in the order of their `seq`: each one recorded
    /// is pushed with the next number, and a rewrite or a compaction only
    /// changes or removes some, in place.
    pub events: Vec<Recorded>,
    /// The number of the last event it recorded: the next one's is one more.
    pub version: u64,
    /// Its version when it last compacted.
    pub compacted: u64,
    /// Each command it accepted, by the id it was sent under.
    pub receipts: HashMap<String, StoredReceipt>,
}

/// A command an instance accepted, as it keeps it by the id it was sent
/// under (upstream's `StoredReceipt`, Platform.ts): where its events end
/// and how many there are, read back from the stream when it is sent again,
/// and its reply.
pub(crate) struct StoredReceipt {
    /// The instance's version after it.
    pub version: u64,
    /// How many events it recorded.
    pub count: u64,
    pub reply: Val,
    /// What told it apart, when its caller named its id: a command sent
    /// again under the id that differs is not applied.
    pub fingerprint: Option<Val>,
}

/// A command a decision accepted, as the model keeps it by the id it was
/// sent under (upstream's stored `DecisionReceiptJson`): the streams it was
/// decided on, where each of its events sits (an instance's place in
/// `streams`, and the event's number there), read back when it is sent
/// again, and its reply.
pub(crate) struct StoredDecision {
    pub commits: Vec<Commit>,
    pub at: Vec<(usize, u64)>,
    pub reply: Val,
}

impl Instance {
    pub(crate) fn id(&self) -> &str {
        self.source.key()
    }

    /// The events it holds numbered after `from` and up to `to` (`from <= to`).
    pub(crate) fn between(&self, from: u64, to: u64) -> &[Recorded] {
        let start = self.events.partition_point(|recorded| recorded.seq <= from);
        let end = self.events.partition_point(|recorded| recorded.seq <= to);
        &self.events[start..end]
    }

    /// The event it holds numbered `seq`, if it still holds it.
    pub(crate) fn recorded(&self, seq: u64) -> Option<&Recorded> {
        let at = (self.events).binary_search_by_key(&seq, |recorded| recorded.seq);
        at.ok().map(|at| &self.events[at])
    }
}

/// One event an instance holds, with where it sits on the stream.
#[derive(Clone)]
pub(crate) struct Recorded {
    /// The event: the one its deliveries carry.
    pub event: Val,
    /// Its number on the stream: a removed one leaves a gap.
    pub seq: u64,
    /// What recorded it.
    pub cause: Rc<Cause>,
    /// When it was committed.
    pub at: Moment,
}

impl Recorded {
    /// Its envelope, on the instance `id` of `stream`.
    pub(crate) fn envelope<'a>(&'a self, id: &'a str, stream: &'a str) -> Envelope<'a> {
        Envelope::new(
            id,
            stream,
            self.seq,
            self.at.into(),
            &self.cause.command_id,
            &self.cause.correlation_id,
        )
    }
}

/// What the events of one commit carry besides themselves (upstream's
/// stored envelope): the command that recorded them, the flow it belongs
/// to, and the span it was decided in, which what they cause continues or
/// links to.
pub(crate) struct Cause {
    pub command_id: String,
    pub correlation_id: String,
    /// The decide span, when a tracer recorded it: history and roll-ups have none.
    pub trace: Option<SpanContext>,
}

impl Cause {
    /// What recorded history or a roll-up: its own flow, and no span.
    pub(crate) fn untraced(command_id: &str) -> Rc<Cause> {
        Rc::new(Cause {
            command_id: command_id.to_string(),
            correlation_id: command_id.to_string(),
            trace: None,
        })
    }
}

/// Whether a run holds the state after each commit to its aggregate's
/// invariants, and each step that records an event to its transitions:
/// only a run that reads what breaks them does, or one told to refuse what
/// breaks an invariant.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Rules {
    /// `Verify`: every commit is held to them, and each one broken is kept.
    Held,
    /// A story or a host, by default: as upstream's, it calls an invariant
    /// only when a rewrite refolds an instance.
    #[default]
    Unheld,
    /// A story or a host told to enforce invariants: a command whose events
    /// would leave an instance breaking one of its aggregate's invariants is
    /// not committed, and dies (`InMemory::enforce_invariants`,
    /// `HostBuilder::enforce_invariants`). History a story is given, rewrites
    /// and compactions are not held to them here.
    Enforced,
}

/// A rule of an aggregate that a commit broke.
#[derive(Clone, Debug)]
pub(crate) struct Violation {
    pub rule: RuleId,
    pub detail: String,
}

/// A run's state: everything in it that changes as it runs.
pub(crate) struct Inner {
    pub now: Moment,
    pub streams: Vec<Instance>,
    /// Each instance's place in `streams`, by its aggregate's place in the model and its id.
    pub(super) index: Vec<HashMap<String, usize>>,
    /// Every committed event, in order: its stream and its number there. A
    /// rewrite may have removed the event since; its entry stays.
    pub commits: Vec<(usize, u64)>,
    /// Each command a decision accepted, by the decision's place in the
    /// model and the id the command was sent under.
    pub decided: HashMap<(usize, String), StoredDecision>,
    /// Each rewrite run, by its instance and its id.
    pub rewrites: HashMap<RanRewrite, RewriteRecord>,
    /// Every event committed to the views and projections, in order (a
    /// rewrite changes it, a compaction only adds to it): what a rewrite
    /// replays to rebuild them. Kept only when the model lists a rewrite
    /// ([`ModelDef::keeps_journal`]).
    pub journal: Vec<Delivery>,
    /// Every input each projection was given, in order: kept as the journal is.
    pub inputs: Vec<Logged>,
    pub views: Views,
    /// How many events each view key folded: the last one's position, by
    /// the view's name and the key.
    pub folds: BTreeMap<(Name, String), u64>,
    /// The first `seq` of an aggregate's stream each view key folded, by the
    /// view (its place in the model), the key and the stream: a roll-up of
    /// events it holds is skipped. Kept only when the model lists a
    /// compaction ([`ModelDef::keeps_folds`]).
    pub folded: HashMap<(usize, String, StreamRef), u64>,
    pub emitted: EmittedLog,
    /// The story's vault: which subjects' keys are shredded.
    pub vault: Vault,
    /// Every key of every stream the projections write.
    pub entries: EntryLog,
    pub entry_meta: EntryMeta,
    /// How many inputs each projection key was given: the last one's
    /// position, by the projection's place in the model, then the key.
    pub positions: Vec<HashMap<String, u64>>,
    /// Every task, by its id: the order they were queued in.
    pub tasks: BTreeMap<u64, Task>,
    pub(super) counter: u64,
    pub(crate) polling: Polling,
    pub calls: Vec<Call<Waiting>>,
    pub observed: Vec<Call<Ran>>,
    pub scheduled: Vec<Scheduled>,
    /// Every command scheduled by id, by the instance's stream and that id.
    pub armed: HashMap<ScheduleKey, Armed>,
    pub sagas: BTreeMap<RunKey, RunStatus>,
    pub signals: HashMap<SignalKey, Val>,
    /// Tasks waiting for a saga run to end: the run and the task.
    pub run_waiters: Vec<(RunKey, u64)>,
    /// The runs interrupted that have not ended yet.
    pub interrupts: BTreeSet<RunKey>,
    pub deaths: Vec<Death>,
    pub failures: Vec<Failure>,
    /// The rules each commit broke, when they are held (`Rules::Held`).
    pub violations: Vec<Violation>,
    /// How many times each of the aggregates' rules was looked at.
    pub seen: HashMap<RuleId, usize>,
    /// The first fault of a host callback: the run halts at its next check point.
    pub fault: Option<Fault>,
}

/// What the task being polled said and did in its poll. Between polls it
/// names no task, and what is read and written then is no unit's.
#[derive(Default)]
pub(crate) struct Polling {
    pub task: Option<u64>,
    pub note: Option<Note>,
    /// A real call of the task is still in flight.
    pub external: bool,
    /// What the unit read and wrote.
    pub access: Access,
}

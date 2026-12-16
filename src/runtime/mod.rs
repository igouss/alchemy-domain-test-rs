//! The in-memory host a story runs a model on. Policies and sagas run as tasks, one unit at a
//! time, in an order the story picks.

use crate::block::{Name, StreamRef};
use crate::dynamic::{OperationRef, Val};
use crate::{Defect, Exit};
use std::cell::RefCell;
use std::fmt::{self, Debug};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

mod access;
mod client;
mod clock;
mod decide;
mod deliver;
mod drive;
mod effects;
mod failure;
mod handlers;
mod hash;
mod host;
mod inner;
mod keys;
mod rewrite;
mod run;
mod telemetry;
mod wiring;

pub(crate) use access::{Access, Accesses, Resource};
pub(crate) use client::{
    Asking, Judging, ReadOf, Scheduling, Starting, Unschedulable, ask, judge, schedule, start,
    unschedule,
};
pub(crate) use clock::Moment;
pub(crate) use decide::{Decided, Parent, SendMeta, Undecided, decide, send, targets};
pub(crate) use deliver::{
    Batch, Delivery, DeliveryId, EmittedLog, Logged, Provenance, Revision, RouteChange, Row, Views,
};
pub(crate) use deliver::{EmissionVal, Handling};
pub(crate) use drive::*;
pub use effects::*;
pub(crate) use failure::{Failure, RuntimeFailure, Unbuilt, Unsettled};
pub(crate) use handlers::{Handlers, refusal};
pub(crate) use hash::FastMap;
pub(crate) use host::{
    Cause, Inner, Instance, Polling, Recorded, Rules, StoredDecision, StoredReceipt, Violation,
};
pub(crate) use keys::{KeyedMap, RunKey, ScheduleKey, SignalKey};
pub(crate) use rewrite::{RanRewrite, RewriteFailure, RewriteRecord, RewriteRun, Untaken};
pub(crate) use run::{Run, Runtime, Setup, new_runtime};
pub(crate) use telemetry::{Consumer, Ended, RunTelemetry, TaskSpan, millis_between};
pub(crate) use wiring::{Holding, Wired, Wiring};

pub(crate) type Shared = Rc<Run>;
pub(crate) type LocalFut = Pin<Box<dyn Future<Output = ()>>>;
/// What a task said as its poll returned `Pending`. Nothing said: it waits on the outside world.
/// When several branches of one task (see [`crate::all`](crate::effects::all)) pause in one poll, their notes merge:
/// see [`Note::merge`].
pub(crate) enum Note {
    /// It is about to do this, and waits for its turn.
    Yielded(Rc<str>),
    /// It is still in the middle of its turn, and waits for the host it runs on
    /// (a JavaScript promise chain, say) to reach its next effect. Nothing else
    /// runs until it does: its turn ends where a native task's would.
    Busy,
    /// It waits for the story: an answer, a signal, or the clock.
    Parked {
        wake_at: Option<Moment>,
        signal: Option<Name>,
    },
    /// It ends interrupted: a saga run interrupted where it waits, or a task
    /// that waited for a run that was.
    Interrupted,
    Died(Defect),
}

impl Note {
    /// Two branches' notes as one, the more final winning. When one branch yields and another
    /// waits for its host, the task's turn ends and the waiting branch goes on at its next one.
    /// A task waits on one signal at a time.
    pub(crate) fn merge(self, other: Note) -> Note {
        match (self, other) {
            (died @ Note::Died(_), _) | (_, died @ Note::Died(_)) => died,
            (Note::Interrupted, _) | (_, Note::Interrupted) => Note::Interrupted,
            (yielded @ Note::Yielded(_), _) | (_, yielded @ Note::Yielded(_)) => yielded,
            (Note::Busy, _) | (_, Note::Busy) => Note::Busy,
            (
                Note::Parked { wake_at: first, signal },
                Note::Parked { wake_at: second, signal: other },
            ) => Note::Parked {
                wake_at: match (first, second) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                },
                signal: signal.or(other),
            },
        }
    }
}

#[derive(Clone)]
pub(crate) enum TaskState {
    Ready,
    Parked { wake_at: Option<Moment>, signal: Option<Name> },
    External,
    Busy,
}

/// What a task is, as every replay of a story knows it: where it came from,
/// never how a report shows it. Two tasks ready at once never share one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TaskKey {
    Policy {
        policy: Name,
        key: Rc<str>,
        route: Option<Name>,
        delivery: Rc<DeliveryId>,
        /// It handles the event a second time.
        again: bool,
    },
    Saga(RunKey),
    /// A scheduled command firing, by its instance's stream and the id it is
    /// sent with (derived from its scheduler's, so stable across replays).
    Scheduled {
        stream: StreamRef,
        command_id: Rc<str>,
    },
}

impl TaskKey {
    /// The policy, when it is a policy handling its event a second time.
    pub(crate) fn redelivered(&self) -> Option<&Name> {
        match self {
            TaskKey::Policy { policy, again: true, .. } => Some(policy),
            _ => None,
        }
    }
}

/// One turn of a task: what a scheduler orders. A task's turn ends when it
/// yields (a saga's step, a call), and the next is another unit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Unit {
    pub task: TaskKey,
    pub turn: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct TaskLabel {
    base: Rc<str>,
    what: Option<Rc<str>>,
    turn: u32,
}

impl fmt::Display for TaskLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.what {
            None => f.write_str(&self.base),
            Some(what) if self.turn > 1 => {
                write!(f, "{} → {what} (step {})", self.base, self.turn)
            }
            Some(what) => write!(f, "{} → {what}", self.base),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub unit: Unit,
    pub label: TaskLabel,
}

/// A policy's key: its triggers for one key run one at a time, in order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Serial {
    pub policy: Name,
    pub key: Rc<str>,
}

pub(crate) struct Task {
    pub base: Rc<str>,
    pub yielded: Option<Rc<str>>,
    pub serial: Option<Serial>,
    pub ticket: u64,
    pub state: TaskState,
    pub key: TaskKey,
    pub turn: u32,
    /// The span it runs in (a policy's reaction, a saga run), when the run
    /// records telemetry: it starts as the task first runs, and the task
    /// lets go of it as it ends.
    pub span: Option<Rc<TaskSpan>>,
    /// What makes its future, until it first runs: then the runtime holds that.
    start: Option<Start>,
}

impl Task {
    pub(crate) fn unit(&self) -> Unit {
        Unit { task: self.key.clone(), turn: self.turn }
    }

    pub(crate) fn ready(&self) -> Ready {
        Ready {
            unit: self.unit(),
            label: TaskLabel {
                base: self.base.clone(),
                what: self.yielded.clone(),
                turn: self.turn,
            },
        }
    }
}

pub(crate) type Start = Box<dyn FnOnce(&Shared) -> LocalFut>;

/// A call to an external operation, and how far a story got with it.
pub(crate) struct Call<T> {
    /// The operation: two operations may share a system and a name.
    pub operation: OperationRef,
    pub args: Val,
    /// The name a `call_as` step gave it.
    pub tag: Option<String>,
    /// A `call` step checked its arguments.
    pub expected: bool,
    pub how: T,
}

impl<T> Call<T> {
    fn new(operation: OperationRef, args: Val, how: T) -> Self {
        Call { operation, args, tag: None, expected: false, how }
    }

    pub(crate) fn shown(&self, show: &dyn Fn(&Val) -> String) -> String {
        format!("{}({})", self.operation.full_name(), show(&self.args))
    }
}

/// A call to a stubbed operation waits for the story's answer.
pub(crate) struct Waiting {
    pub slot: Rc<RefCell<Option<Exit<Val, Val>>>>,
    pub task: u64,
}

/// A call to an operation that is not stubbed ran through its adapter.
pub(crate) struct Ran {
    id: u64,
    pub exit: Option<Exit<Val, Val>>,
}

pub(crate) struct Scheduled {
    pub at: Moment,
    pub name: String,
    pub armed: ScheduleKey,
    /// The id the command is sent with when it fires.
    pub command_id: Rc<str>,
    pub order: u64,
    start: Start,
}

/// The latest command scheduled under one id on one instance, kept after it
/// fires: upstream's `scheduled` entry (InMemory.ts), which `unschedule`
/// reads. It ran when its instance keeps a receipt under its command id.
pub(crate) struct Armed {
    /// The id the command is sent with when it fires: derived, as a send's is.
    pub command_id: Rc<str>,
    pub at: Moment,
    pub cancelled: bool,
}

#[derive(Clone)]
pub(crate) enum RunStatus {
    Running,
    /// Its output, or its rejection.
    Ended(Result<Val, Val>),
    Interrupted,
    Died(Defect),
}

pub(crate) struct Death {
    pub run: RunKey,
    pub defect: Defect,
}

/// Run a future to its end on this thread, sleeping while it waits: for an
/// embedder with no executor of its own, to await
/// [`Host::settle`](crate::host::Host::settle) or a saga's result.
/// See [the effects module's example](crate::effects#examples).
pub fn block_on<F: Future>(future: F) -> F::Output {
    use std::sync::Arc;
    use std::task::{Wake, Waker};
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => std::thread::park(),
        }
    }
}

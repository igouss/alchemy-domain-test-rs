//! The in-memory host a story runs a model on: event streams, views, and the
//! policies and sagas as tasks it runs one unit at a time, in an order the
//! story picks.

use crate::dynamic::{Fault, Name, OperationKey, OperationRef, StreamRef, Val};
use crate::message::{Defect, Exit};
use crate::telemetry::SpanContext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

mod access;
mod client;
mod decide;
mod deliver;
mod drive;
mod effects;
mod failure;
mod handlers;
mod host;
mod inner;
mod keys;
mod rewrite;
mod telemetry;

pub(crate) use access::{Access, Resource};
pub(crate) use client::{
    Asking, Scheduling, Starting, Unschedulable, ask, query_at, schedule, start, unschedule,
};
pub use client::{Due, ScheduleReceipt, UnscheduleError, Unscheduled};
pub(crate) use decide::{Decided, SendMeta, Undecided, decide, send, targets};
pub use deliver::EmissionVal;
pub(crate) use deliver::{Delivery, DeliveryId, EmittedLog, Logged, Revision, RouteChange, Views};
pub(crate) use drive::*;
pub use effects::*;
pub(crate) use failure::{Failure, Halted, RuntimeFailure};
pub(crate) use handlers::{Handlers, Unbuilt, refusal};
pub(crate) use host::{
    Cause, Inner, Instance, Recorded, Rules, Runtime, StoredDecision, StoredReceipt, Violation,
    new_runtime,
};
pub(crate) use keys::{RunKey, ScheduleKey, SignalKey};
pub(crate) use rewrite::{RanRewrite, RewriteFailure, RewriteRecord, RewriteRun, Untaken};
pub(crate) use telemetry::{Ended, Run, RunTelemetry, TaskSpan, millis_between};

pub(crate) type Shared = Rc<RefCell<Inner>>;
pub(crate) type LocalFut = Pin<Box<dyn Future<Output = ()>>>;
/// How a story runs an operation for real: given a call's arguments and the
/// span the call runs in (when a tracer records one), how the call ends, or
/// the fault of the host's adapter (which halts the run).
pub(crate) type DynAdapter = Rc<
    dyn Fn(
        Val,
        Option<SpanContext>,
    ) -> Pin<Box<dyn Future<Output = Result<Exit<Val, Val>, Fault>>>>,
>;

/// A story's adapter of an operation.
#[derive(Clone)]
pub(crate) struct Adapter {
    pub call: DynAdapter,
    /// It records each call's span and count itself (upstream's
    /// `observeOps`): the runtime records neither, and runs it in the
    /// caller's span rather than a call span of its own.
    pub observes_calls: bool,
}

/// How a run is set up around its model: which external operations a story
/// answers itself, and the adapters of the others, each by the key the
/// operation is called by; who runs it; and the rules it holds its commits to.
#[derive(Clone, Default)]
pub(crate) struct Wiring {
    pub stubbed: HashSet<OperationKey>,
    pub adapters: HashMap<OperationKey, Adapter>,
    /// Who runs the model, as a call nothing answers says.
    pub runner: Runner,
    /// Whether each commit is held to its aggregate's rules: `Verify` holds
    /// every one, a story or a host none unless told to enforce invariants.
    pub rules: Rules,
}

/// Who runs a model: a story (or `Verify`), or a host's embedder.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Runner {
    #[default]
    Story,
    Host,
}

/// What a task said as its poll returned `Pending`. Nothing said: it waits on the outside world.
/// When several branches of one task (see [`crate::all`](crate::effects::all)) pause in one poll, their notes merge:
/// see [`Note::merge`].
pub(crate) enum Note {
    /// It is about to do this, and waits for its turn.
    Yielded(String),
    /// It is still in the middle of its turn, and waits for the host it runs on
    /// (a JavaScript promise chain, say) to reach its next effect. Nothing else
    /// runs until it does: its turn ends where a native task's would.
    Busy,
    /// It waits for the story: an answer, a signal, or the clock.
    Parked {
        wake_at: Option<i64>,
        signal: Option<Name>,
    },
    /// It ends interrupted: a saga run interrupted where it waits, or a task
    /// that waited for a run that was.
    Interrupted,
    Died(Defect),
}

impl Note {
    /// Two branches' notes as one: a death ends the task, then an interruption; a branch that yields
    /// ends the task's turn, and the task runs again at its next one (a branch
    /// waiting for its host goes on then); a branch that waits for its host
    /// keeps the turn; two parked branches wake at the earlier time. A task
    /// waits on one signal at a time: the first a branch parked on.
    pub(crate) fn merge(self, other: Note) -> Note {
        match (self, other) {
            (died @ Note::Died(_), _) | (_, died @ Note::Died(_)) => died,
            (Note::Interrupted, _) | (_, Note::Interrupted) => Note::Interrupted,
            (yielded @ Note::Yielded(_), _) | (_, yielded @ Note::Yielded(_)) => yielded,
            (Note::Busy, _) | (_, Note::Busy) => Note::Busy,
            (
                Note::Parked {
                    wake_at: first,
                    signal,
                },
                Note::Parked {
                    wake_at: second,
                    signal: other,
                },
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TaskState {
    Ready,
    Parked,
    External,
    /// In the middle of its turn, waiting for its host: see [`Note::Busy`].
    Busy,
}

/// What a task is, as every replay of a story knows it: where it came from,
/// never how a report shows it. Two tasks ready at once never share one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TaskKey {
    /// A policy's reaction to one delivery, for one key and route.
    Policy {
        policy: Name,
        key: String,
        route: Option<Name>,
        delivery: Rc<DeliveryId>,
    },
    /// A saga run.
    Saga(RunKey),
    /// A scheduled command firing, by its instance's stream and the id it is
    /// sent with (derived from its scheduler's, so stable across replays).
    Scheduled {
        stream: StreamRef,
        command_id: String,
    },
}

/// One turn of a task: what a scheduler orders. A task's turn ends when it
/// yields (a saga's step, a call), and the next is another unit.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Unit {
    pub task: TaskKey,
    pub turn: u32,
}

/// A unit that can run, and how a report shows it.
#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub unit: Unit,
    pub label: String,
}

/// A policy's key: its triggers for one key run one at a time, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Serial {
    pub policy: Name,
    pub key: String,
}

pub(crate) struct Task {
    pub id: u64,
    pub base: String,
    pub label: String,
    pub serial: Option<Serial>,
    pub ticket: u64,
    pub state: TaskState,
    pub key: TaskKey,
    pub turn: u32,
    pub wake_at: Option<i64>,
    pub signal: Option<Name>,
    /// The span it runs in (a policy's reaction, a saga run), when the run
    /// records telemetry: it starts as the task first runs, and the task
    /// lets go of it as it ends.
    pub span: Option<Rc<TaskSpan>>,
    /// What it runs. A task being polled is out of the queue (`run_unit`
    /// takes it out for the poll, and puts it back unless it ended).
    body: Body,
}

/// The future a task makes at its first poll, on the runtime that polls it.
pub(crate) type Start = Box<dyn FnOnce(&Shared) -> LocalFut>;

/// What a task runs.
enum Body {
    /// Never polled: its future is made when it first is.
    Start(Start),
    /// Polled, and not done.
    Started(LocalFut),
}

#[derive(Clone)]
pub(crate) enum Answer {
    Success(Val),
    Failure(Val),
    Die(Defect),
}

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
        Call {
            operation,
            args,
            tag: None,
            expected: false,
            how,
        }
    }

    /// `System.op(args)`, with the arguments as a dialect shows them.
    pub fn shown(&self, show: &dyn Fn(&dyn Debug) -> String) -> String {
        format!("{}({})", self.operation.full_name(), show(&self.args))
    }
}

/// A call to a stubbed operation waits for the story's answer.
pub(crate) struct Waiting {
    pub slot: Rc<RefCell<Option<Answer>>>,
    pub task: u64,
}

/// A call to an operation that is not stubbed ran through its adapter.
pub(crate) struct Ran {
    id: u64,
    /// How the call ended, once it has.
    pub exit: Option<Answer>,
}

pub(crate) struct Scheduled {
    pub at: i64,
    pub name: String,
    /// The instance's stream and the id the command is scheduled under.
    pub armed: ScheduleKey,
    /// The id the command is sent with when it fires.
    pub command_id: String,
    pub order: u64,
    start: Start,
}

/// The latest command scheduled under one id on one instance, kept after it
/// fires: upstream's `scheduled` entry (InMemory.ts), which `unschedule`
/// reads. It ran when its instance keeps a receipt under its command id.
pub(crate) struct Armed {
    /// The id the command is sent with when it fires: derived, as a send's is.
    pub command_id: String,
    /// When it is due.
    pub at: crate::time::Timestamp,
    pub cancelled: bool,
}

#[derive(Clone)]
pub(crate) enum RunStatus {
    Running,
    /// Its output, or its rejection.
    Ended(Result<Val, Val>),
    /// It was interrupted, and stopped where it waited.
    Interrupted,
    Died(Defect),
}

/// A saga run that died, and its defect.
pub(crate) struct Death {
    pub run: RunKey,
    pub defect: Defect,
}

/// Run a future to its end on this thread, sleeping while it waits.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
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

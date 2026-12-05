//! The in-memory host a story runs a model on: event streams, views, and the
//! policies and sagas as tasks it runs one unit at a time, in an order the
//! story picks.

use crate::domain::{Aggregate, Operation};
use crate::model::{ModelDef, Views};
use crate::value::{Opaque, short_type_name};
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};

mod drive;
mod effects;
mod inner;

pub(crate) use drive::*;
pub use effects::*;

pub(crate) type Shared = Rc<RefCell<Inner>>;
pub(crate) type LocalFut = Pin<Box<dyn Future<Output = ()>>>;
pub(crate) type Adapter<O> = Box<
    dyn Fn(
        O,
    ) -> Pin<
        Box<dyn Future<Output = Result<<O as Operation>::Output, <O as Operation>::Error>>>,
    >,
>;

/// Which external operations a story answers itself, and the adapters of the others.
#[derive(Clone, Default)]
pub(crate) struct Wiring {
    pub stubbed: HashSet<TypeId>,
    pub adapters: HashMap<TypeId, Rc<dyn Any>>,
}

/// One instance's events and state, as the code that does not know its aggregate reads it.
pub(crate) trait AnyStream {
    fn aggregate(&self) -> &'static str;
    fn id(&self) -> &str;
    fn len(&self) -> usize;
    fn state(&self) -> &dyn Opaque;
    fn event(&self, at: usize) -> &dyn Debug;
    /// The command that recorded an event.
    fn command_id(&self, at: usize) -> &str;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

pub(crate) struct Stream<A: Aggregate> {
    pub id: String,
    pub state: A::State,
    pub events: Vec<A::Event>,
    command_ids: Vec<String>,
}

impl<A: Aggregate> AnyStream for Stream<A> {
    fn aggregate(&self) -> &'static str {
        A::NAME
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn len(&self) -> usize {
        self.events.len()
    }
    fn state(&self) -> &dyn Opaque {
        &self.state
    }
    fn event(&self, at: usize) -> &dyn Debug {
        &self.events[at]
    }
    fn command_id(&self, at: usize) -> &str {
        &self.command_ids[at]
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// What a task said as its poll returned `Pending`. Nothing said: it waits on the outside world.
pub(crate) enum Note {
    /// It is about to do this, and waits for its turn.
    Yielded(String),
    /// It waits for the story: an answer, a signal, or the clock.
    Parked {
        wake_at: Option<i64>,
        signal: Option<String>,
    },
    Died(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TaskState {
    Ready,
    Parked,
    External,
}

pub(crate) enum TaskKind {
    Policy,
    Saga { name: String, key: String },
    Scheduled,
}

pub(crate) struct Task {
    pub id: u64,
    pub base: String,
    pub label: String,
    /// Tasks with the same key run one at a time, in the order they were queued.
    pub serial: Option<String>,
    pub ticket: u64,
    pub state: TaskState,
    pub kind: TaskKind,
    pub unit: u32,
    pub wake_at: Option<i64>,
    pub signal: Option<String>,
    fut: Option<LocalFut>,
    start: Option<Box<dyn FnOnce() -> LocalFut>>,
}

#[derive(Clone)]
pub(crate) enum Answer {
    Success(Rc<dyn Opaque>),
    Failure(Rc<dyn Opaque>),
    Die(String),
}

/// A call to an external operation, and how far a story got with it.
pub(crate) struct Call<T> {
    /// The operation's type: two operations may share a system and a name.
    pub operation: TypeId,
    /// The operation's type name, as a story step names it.
    pub name: &'static str,
    pub system: &'static str,
    pub op: &'static str,
    pub args: Rc<dyn Opaque>,
    /// The name a `call_as` step gave it.
    pub tag: Option<String>,
    /// A `call` step checked its arguments.
    pub expected: bool,
    pub how: T,
}

impl<T> Call<T> {
    fn new<O: Operation>(operation: &O, how: T) -> Self {
        Call {
            operation: TypeId::of::<O>(),
            name: short_type_name::<O>(),
            system: O::SYSTEM,
            op: O::NAME,
            args: Rc::new(operation.clone()),
            tag: None,
            expected: false,
            how,
        }
    }

    pub fn shown(&self) -> String {
        format!("{}.{}({:?})", self.system, self.op, self.args)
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
    /// How the call ended: a `Result` of the operation's output and error.
    pub exit: Option<Rc<dyn Opaque>>,
}

pub(crate) struct Scheduled {
    pub at: i64,
    pub name: String,
    pub order: u64,
    start: Box<dyn FnOnce() -> LocalFut>,
}

pub(crate) enum RunStatus {
    Running,
    /// A `Result` of the saga's output and rejection.
    Ended(Rc<dyn Any>),
    Died(String),
}

pub(crate) struct Death {
    pub saga: String,
    pub key: String,
    pub defect: String,
}

/// A rule of an aggregate that a commit broke.
#[derive(Clone, Debug)]
pub(crate) struct Violation {
    pub rule: String,
    pub detail: String,
}

pub(crate) struct Inner {
    me: Weak<RefCell<Inner>>,
    pub model: Rc<ModelDef>,
    pub wiring: Rc<Wiring>,
    pub now: i64,
    pub streams: Vec<Box<dyn AnyStream>>,
    index: HashMap<String, usize>,
    /// Every committed event, in order: its stream and its index there.
    pub commits: Vec<(usize, usize)>,
    pub views: Views,
    pub tasks: Vec<Task>,
    counter: u64,
    note: Option<Note>,
    /// The task being polled.
    current: Option<u64>,
    touched: Vec<String>,
    pub calls: Vec<Call<Waiting>>,
    pub observed: Vec<Call<Ran>>,
    pub scheduled: Vec<Scheduled>,
    pub sagas: BTreeMap<(String, String), RunStatus>,
    pub signals: HashMap<(String, String, String), Rc<dyn Opaque>>,
    pub deaths: Vec<Death>,
    pub failures: Vec<String>,
    pub violations: Vec<Violation>,
    /// How many times each of the aggregates' rules was looked at.
    pub seen: HashMap<String, usize>,
}

pub(crate) fn new_runtime(model: Rc<ModelDef>, wiring: Rc<Wiring>, now: i64) -> Shared {
    Rc::new_cyclic(|me| {
        RefCell::new(Inner {
            me: me.clone(),
            model,
            wiring,
            now,
            streams: Vec::new(),
            index: HashMap::new(),
            commits: Vec::new(),
            views: BTreeMap::new(),
            tasks: Vec::new(),
            counter: 0,
            note: None,
            current: None,
            touched: Vec::new(),
            calls: Vec::new(),
            observed: Vec::new(),
            scheduled: Vec::new(),
            sagas: BTreeMap::new(),
            signals: HashMap::new(),
            deaths: Vec::new(),
            failures: Vec::new(),
            violations: Vec::new(),
            seen: HashMap::new(),
        })
    })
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

pub(crate) fn erase_adapter<O, F, Fut>(adapter: F) -> Rc<dyn Any>
where
    O: Operation,
    F: Fn(O) -> Fut + 'static,
    Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
{
    let boxed: Adapter<O> = Box::new(move |operation| Box::pin(adapter(operation)));
    Rc::new(boxed)
}

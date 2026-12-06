//! A host: a model run outside a story, driven by its embedder (upstream's
//! `InMemory` platform, with its `Control`), on the same runtime a story
//! runs on and through the same operations its steps use.
//!
//! A [`Host`] is built from a [`Model`] with the adapters of the external
//! operations it calls, its telemetry, the services its callers provide
//! and the time its clock starts at. Its embedder then sends commands,
//! schedules them, reads instances, views, streams and queries, runs
//! rewrites and compactions, starts and signals sagas, and moves the clock.
//! Nothing a command causes runs until [`settle`](Host::settle): the policies,
//! saga steps and scheduled commands that are ready run, in the order they
//! were queued, and the adapters' real calls are awaited, until nothing is
//! left to run.
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::host::{Host, block_on};
//! # use bank_domain::*;
//! let host = Host::builder(bank())
//!     .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
//!     .build()
//!     .unwrap();
//! let receipt = host
//!     .send(DepositMoney { account_id: "a-1".into(), amount: 100.into() })
//!     .unwrap();
//! assert_eq!(receipt.reply, Balance { balance: 100.into() });
//! // The policies the deposit triggers run as the host settles.
//! block_on(host.settle()).unwrap();
//! assert_eq!(host.version(&Account::at("a-1")), 1);
//! ```

mod clock;
mod commands;
mod dyn_host;
mod error;
mod reads;
mod revisions;
mod sagas;
mod schedules;

pub use crate::runtime::{Due, ScheduleReceipt, UnscheduleError, Unscheduled};
pub use clock::{Committed, SagaDeath};
pub use commands::SendOptions;
pub(crate) use commands::Unsent;
pub use dyn_host::{DynHost, DynHostBuilder};
pub use error::{
    BuildError, ClockMovedBack, CompactError, Failure, NotRewritten, QueryError, RewriteError,
    SagaError, ScheduleError, SendError, SettleError,
};
pub use reads::StoredEvent;
pub use sagas::SagaExecution;

use crate::dynamic::Fault;
use crate::message::Exit;
use crate::model::{Model, Services};
use crate::runtime::{Adapter, Rules, Runner, Runtime, Shared, Wiring, new_runtime};
use crate::saga::{Operation, adapter_of};
use crate::story::START;
use crate::telemetry::{Instruments, Meter, SpanContext, Tracer};
use crate::time::Timestamp;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::task::Waker;

/// A model running outside a story: see [the module](self).
///
/// Every method takes `&self`, so an adapter's call or a task waiting on a
/// saga's result can hold the host while it settles. Each failure is a
/// typed result. A host callback's fault halts it: from then on each
/// operation that runs the model's code (a send, a schedule, a query, a
/// rewrite, a compaction, a settle) answers with that fault. Dropping it
/// releases what its handlers hold; [`close`](Self::close) does so and says
/// how that went.
pub struct Host {
    rt: Runtime,
    /// What every caller is provided, under what a caller provides itself.
    services: Services,
    /// The last id the host derived for a command or a rewrite.
    ids: Cell<u64>,
    /// It is settling, in the middle of running a unit: an adapter's call
    /// that settles again would run units inside one.
    driving: Cell<bool>,
    /// What waits for a saga run to end: woken after each settle, as only
    /// running the model ends a run.
    waiting: RefCell<Vec<Waker>>,
}

/// What a [`Host`] is built with: see [`Host::builder`].
pub struct HostBuilder {
    model: Model,
    wiring: Wiring,
    instruments: Instruments,
    services: Services,
    start: Timestamp,
}

/// Who calls a host: the services the call provides, over the host's own,
/// and the span it is made in, which its own span continues (by default the
/// one the host runs in, if any).
#[derive(Clone, Default)]
pub struct Caller {
    pub(crate) services: Services,
    pub(crate) parent: Option<SpanContext>,
}

impl Caller {
    /// A caller that provides nothing of its own, in the host's span.
    #[must_use]
    pub fn new() -> Caller {
        Caller::default()
    }

    /// With a service provided, as a command's middleware would provide it
    /// (the current actor, say), replacing one of its type.
    #[must_use]
    pub fn provide<T: 'static>(mut self, service: T) -> Caller {
        self.services = self.services.with(service);
        self
    }

    /// In this span, which the host's tracer recorded.
    #[must_use]
    pub fn within(mut self, span: SpanContext) -> Caller {
        self.parent = Some(span);
        self
    }
}

impl Host {
    /// Start building a host of a built model. A model the definition
    /// checks refuse is refused by [`Model::builder`]'s `build`, with the
    /// same `DefinitionError` a story gets.
    #[must_use]
    pub fn builder(model: Model) -> HostBuilder {
        HostBuilder {
            model,
            wiring: Wiring {
                runner: Runner::Host,
                ..Wiring::default()
            },
            instruments: Instruments::default(),
            services: Services::default(),
            start: Timestamp::from_millis(START),
        }
    }

    /// The runtime it runs on.
    fn shared(&self) -> &Shared {
        &self.rt
    }

    /// The next id the host derives for a command or a rewrite its caller
    /// names none for: `host:1`, `host:2`, and so on (upstream draws a
    /// random one; these keep a run repeatable).
    fn next_id(&self) -> String {
        let next = self.ids.get() + 1;
        self.ids.set(next);
        format!("host:{next}")
    }

    /// The services a caller's call is given: the host's, with the caller's over them.
    fn services_of(&self, caller: &Caller) -> Services {
        self.services.clone().overlaid(&caller.services)
    }

    /// The span a call is made in: the caller's, or the one the host runs in.
    fn parent_of(&self, caller: &Caller) -> Option<SpanContext> {
        let telemetry = self.rt.borrow().telemetry.clone();
        if !telemetry.traces() {
            return None;
        }
        caller
            .parent
            .clone()
            .or_else(|| telemetry.story_span().cloned())
    }

    /// The fault that halted it, if one did.
    fn halted(&self) -> Result<(), Fault> {
        match &self.rt.borrow().fault {
            Some(fault) => Err(fault.clone()),
            None => Ok(()),
        }
    }

    /// End the run (upstream's Layer scope closing): release what the
    /// model's handlers hold, latest first.
    ///
    /// # Errors
    /// The first fault of a release; every release runs regardless.
    pub fn close(self) -> Result<(), Fault> {
        let handlers = self.rt.borrow().handlers.clone();
        handlers.resources.release()
    }

    /// Wake what waits for a saga run to end, to look again.
    fn wake(&self) {
        for waker in self.waiting.take() {
            waker.wake();
        }
    }
}

impl HostBuilder {
    /// Run an external operation through this adapter: each call the
    /// model's policies and sagas make runs it. A call to an operation with
    /// no adapter dies with a defect: a host answers nothing itself, as a
    /// story's stub does.
    #[must_use]
    pub fn adapter<O, F, Fut>(self, adapter: F) -> HostBuilder
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
    {
        let adapter = Rc::new(adapter);
        self.adapter_exit::<O, _, _>(move |operation| {
            let call = adapter(operation);
            async move { Exit::from(call.await) }
        })
    }

    /// Like [`adapter`](Self::adapter), for an adapter that can also die
    /// (`Exit::Die`): the policy or saga run that made the call dies with
    /// the defect.
    #[must_use]
    pub fn adapter_exit<O, F, Fut>(mut self, adapter: F) -> HostBuilder
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
    {
        let adapter = Adapter {
            call: adapter_of(adapter),
            observes_calls: false,
        };
        self.wiring
            .adapters
            .insert(crate::dynamic::OperationKey::of::<O>(), adapter);
        self
    }

    /// Record its spans with this tracer: see [`telemetry`](crate::telemetry).
    #[must_use]
    pub fn tracer(mut self, tracer: impl Tracer + 'static) -> HostBuilder {
        self.instruments.tracer = Some(Rc::new(tracer));
        self
    }

    /// Record its metrics with this meter.
    #[must_use]
    pub fn meter(mut self, meter: impl Meter + 'static) -> HostBuilder {
        self.instruments.meter = Some(Rc::new(meter));
        self
    }

    /// Record its spans and metrics with one recorder, a
    /// [`Recorder`](crate::telemetry::Recorder) say.
    #[must_use]
    pub fn telemetry<T: Tracer + Meter + Clone + 'static>(self, telemetry: T) -> HostBuilder {
        self.tracer(telemetry.clone()).meter(telemetry)
    }

    /// Whether to trace each view applying an event (`Domain.view V`), the
    /// busiest span: yes, unless said otherwise (upstream's `telemetry: {
    /// views }` as a model is hosted, Telemetry.ts). A story always does.
    #[must_use]
    pub fn trace_views(mut self, traced: bool) -> HostBuilder {
        self.instruments.untraced_views = !traced;
        self
    }

    /// Run in this span, which the tracer recorded: each span a call starts
    /// continues it, unless its [`Caller`] names another.
    #[must_use]
    pub fn continuing(mut self, span: SpanContext) -> HostBuilder {
        self.instruments.continuing = Some(span);
        self
    }

    /// Provide a service to every call (the current tenant, say), replacing
    /// one of its type. A [`Caller`]'s own go over these.
    #[must_use]
    pub fn provide<T: 'static>(mut self, service: T) -> HostBuilder {
        self.services = self.services.with(service);
        self
    }

    /// Start the clock at this time: 2026-01-01T00:00:00Z, as a story's,
    /// unless it says.
    #[must_use]
    pub fn start(mut self, at: Timestamp) -> HostBuilder {
        self.start = at;
        self
    }

    /// Hold every command to its aggregates' invariants as it commits: one
    /// whose events would leave an instance breaking an invariant records
    /// nothing, and is a defect (`Spend would leave Purse/p-1 breaking its
    /// invariant 'NeverNegative'`): [`SendError::Defect`] to a caller,
    /// and the death of a policy's reaction, a saga run or a scheduled
    /// command that sent it. Every command is, whoever sends it: an
    /// aggregate's, and a decision's on each instance it records on.
    /// Rewrites keep their own check (`InvariantBroken`).
    ///
    /// Without it, as upstream's runtime, a host calls an invariant only
    /// when a rewrite refolds an instance.
    #[must_use]
    pub fn enforce_invariants(mut self) -> HostBuilder {
        self.wiring.rules = Rules::Enforced;
        self
    }

    /// The host, with each of the model's handlers built.
    ///
    /// # Errors
    /// The fault of a factory of the model's handlers, or the model refused
    /// by them ([`BuildError`]).
    pub fn build(self) -> Result<Host, BuildError> {
        let rt = new_runtime(
            self.model.0.clone(),
            Rc::new(self.wiring),
            self.instruments,
            self.start.millis(),
        )?;
        Ok(Host {
            rt,
            services: self.services,
            ids: Cell::new(0),
            driving: Cell::new(false),
            waiting: RefCell::new(Vec::new()),
        })
    }
}

/// Run a future to its end on this thread, sleeping while it waits: for an
/// embedder with no executor of its own, to await [`Host::settle`] or a
/// saga's result.
pub fn block_on<F: Future>(future: F) -> F::Output {
    crate::runtime::block_on(future)
}

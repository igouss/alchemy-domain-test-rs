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
//! # Examples
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::aggregate::{CommandIdReused, Commit, Receipt};
//! # use alchemy_domain_test::host::{Caller, Committed, Host, HostBuilder, HostError};
//! # use alchemy_domain_test::host::{SendOptions, StoredEvent, block_on};
//! # use bank_domain::*;
//! # use alchemy_domain_test::DefinitionError;
//! /// The bank, with the adapter each of its hosts needs.
//! fn bank_host() -> Result<HostBuilder, DefinitionError> {
//!     Ok(Host::builder(bank()?).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) }))
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let host = bank_host()?.provide(CurrentActor::Customer("sam")).build().unwrap();
//!     host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
//!     let deposit = DepositMoney { account_id: "a-1", amount: 100 };
//!     let receipt: Receipt<Balance> =
//!         host.send_with(deposit.clone(), SendOptions::id("deposit-1")).unwrap();
//!     let Commit { stream, version } = &receipt.commits[0];
//!     assert_eq!((stream.to_string(), *version), ("Account/a-1".to_string(), 2));
//!     assert_eq!(receipt.reply, Balance { balance: 100 });
//!     // Sent again under its id, it is answered its first receipt, and not applied again.
//!     let again = host.send_with(deposit, SendOptions::id("deposit-1")).unwrap();
//!     assert_eq!(again.reply, Balance { balance: 100 });
//!     // Another command under that id is not applied either.
//!     let withdraw = WithdrawMoney { account_id: "a-1", amount: 30 };
//!     let reused = host.send_with(withdraw.clone(), SendOptions::id("deposit-1"));
//!     assert!(matches!(reused, Err(HostError::CommandIdReused(CommandIdReused { command_id }))
//!         if command_id == "deposit-1"));
//!     // A caller provides its own services over the host's: Ann does not own the account.
//!     let ann = Caller::new().provide(CurrentActor::Customer("ann"));
//!     let by_ann = host.send_with(withdraw, SendOptions::id("withdraw-1").by(ann));
//!     assert!(matches!(by_ann, Err(HostError::Rejected(WithdrawRejection::NotOwner))));
//!     // The policies the deposit triggers run as the host settles.
//!     block_on(host.settle()).unwrap();
//!     let events: Vec<StoredEvent<AccountEvent>> = host.events(&Account::at("a-1")).unwrap();
//!     assert_eq!(events.iter().map(|stored| stored.seq).collect::<Vec<_>>(), [1, 2]);
//!     assert!(host.commits().iter().all(|Committed { stream, .. }| stream.to_string() == "Account/a-1"));
//!     Ok(())
//! }
//! ```
//!
//! What the model's handlers do as the host settles fails only them: the host goes on, and keeps
//! each failure and each saga run for its embedder to read.
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::host::{Failure, Host, SagaExecution, block_on};
//! # use alchemy_domain_test::saga::SagaStatus;
//! # use bank_domain::*;
//! # use alchemy_domain_test::DefinitionError;
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let host = Host::builder(bank()?)
//!         .adapter_exit::<Refund, _, _>(|_| async { Exit::Die("the processor is down".into()) })
//!         .build()
//!         .unwrap();
//!     // Money settles on an account that is not open: `SettlementRefund` calls the processor.
//!     host.send(RecordSettlement { account_id: "a-9", settlement_id: "s-1", amount: 40 }).unwrap();
//!     block_on(host.settle()).unwrap();
//!     let failures: Vec<Failure> = host.failures();
//!     assert_eq!(failures.len(), 1);
//!     assert!(failures[0].to_string().ends_with("died: the processor is down"), "{}", failures[0]);
//!     // An operator erases a customer: a saga run, named by its saga and key.
//!     let run: SagaExecution = host.start(EraseCustomer, "c-1", ()).unwrap();
//!     assert_eq!((run.saga.to_string(), run.key), ("EraseCustomer".to_string(), "c-1".to_string()));
//!     block_on(host.settle()).unwrap();
//!     assert_eq!(host.status(EraseCustomer, "c-1").unwrap(), SagaStatus::Completed(()));
//!     Ok(())
//! }
//! ```

#[cfg(feature = "wasm")]
mod binding;
mod clock;
mod commands;
mod error;
mod reads;
mod revisions;
mod sagas;
mod schedules;

pub use crate::dynamic::Fault;
pub use crate::runtime::block_on;
pub use clock::{Committed, SagaDeath};
pub use commands::SendOptions;
pub use error::{Failure, HostError};
pub use reads::StoredEvent;
pub use sagas::SagaExecution;

use crate::Exit;
use crate::Model;
use crate::Timestamp;
use crate::dynamic::OperationKey;
use crate::model::{ModelDef, Services};
use crate::runtime::{Moment, Runtime, Unbuilt, Wiring, new_runtime};
use crate::saga::{Operation, exit_adapter, result_adapter};
use crate::story::START;
use crate::telemetry::{Meter, SpanContext, Tracer};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::task::Waker;

/// A model running outside a story: see [the module](self) and [its example](crate::host#examples).
///
/// Every method takes `&self`, so an adapter's call or a task waiting on a
/// saga's result can hold the host while it settles. Each fails with a
/// [`HostError`]. A host callback's fault halts it: from then on each
/// operation that runs the model's code (a send, a schedule, a query, a
/// rewrite, a compaction, a settle) answers with that fault. Dropping it
/// releases what its handlers hold. See [the module's example](crate::host#examples).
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

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").finish_non_exhaustive()
    }
}

/// What a [`Host`] is built with: see [`Host::builder`].
/// See [the module's example](crate::host#examples).
pub struct HostBuilder {
    model: Model,
    wiring: Wiring,
    services: Services,
    start: Timestamp,
}

impl std::fmt::Debug for HostBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostBuilder").field("start", &self.start).finish_non_exhaustive()
    }
}

/// Who calls a host: the services the call provides, over the host's own,
/// and the span it is made in, which its own span continues (by default the
/// one the host runs in, if any). See [the module's example](crate::host#examples).
#[derive(Debug, Clone, Default)]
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
            wiring: Wiring::default().hosted(),
            services: Services::default(),
            start: START.into(),
        }
    }

    /// The next id the host derives for a command or a rewrite its caller
    /// names none for: `host:1`, `host:2`, and so on (upstream draws a
    /// random one; these keep a run repeatable).
    fn next_id(&self) -> String {
        let next = self.ids.get() + 1;
        self.ids.set(next);
        format!("host:{next}")
    }

    fn services_of(&self, caller: &Caller) -> Services {
        self.services.clone().overlaid(&caller.services)
    }

    fn parent_of(&self, span: Option<&SpanContext>) -> Option<SpanContext> {
        let telemetry = &self.rt.setup.telemetry;
        if !telemetry.traces() {
            return None;
        }
        span.or_else(|| telemetry.story_span()).cloned()
    }

    fn model(&self) -> &ModelDef {
        &self.rt.setup.model
    }

    fn halted<R>(&self) -> Result<(), HostError<R>> {
        match &self.rt.state().fault {
            Some(fault) => Err(HostError::Faulted(fault.clone())),
            None => Ok(()),
        }
    }
    fn wake(&self) {
        for waker in self.waiting.take() {
            waker.wake();
        }
    }
}

impl HostBuilder {
    pub(crate) fn wired(mut self, set: impl FnOnce(&mut Wiring)) -> HostBuilder {
        set(&mut self.wiring);
        self
    }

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
        self.wired(|wiring| wiring.adapt(OperationKey::of::<O>(), result_adapter(adapter)))
    }

    /// Like [`adapter`](Self::adapter), for an adapter that can also die
    /// (`Exit::Die`): the policy or saga run that made the call dies with
    /// the defect.
    #[must_use]
    pub fn adapter_exit<O, F, Fut>(self, adapter: F) -> HostBuilder
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
    {
        self.wired(|wiring| wiring.adapt(OperationKey::of::<O>(), exit_adapter(adapter)))
    }

    /// Record its spans with this tracer: see [`telemetry`](crate::telemetry).
    #[must_use]
    pub fn tracer(self, tracer: impl Tracer + 'static) -> HostBuilder {
        self.wired(|wiring| wiring.tracer(tracer))
    }

    /// Record its metrics with this meter.
    #[must_use]
    pub fn meter(self, meter: impl Meter + 'static) -> HostBuilder {
        self.wired(|wiring| wiring.meter(meter))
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
    pub fn trace_views(self, traced: bool) -> HostBuilder {
        self.wired(|wiring| wiring.instruments.untraced_views = !traced)
    }

    /// Run in this span, which the tracer recorded: each span a call starts
    /// continues it, unless its [`Caller`] names another.
    #[must_use]
    pub fn continuing(self, span: SpanContext) -> HostBuilder {
        self.wired(|wiring| wiring.continuing(span))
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
    /// invariant 'NeverNegative'`): [`HostError::Defect`] to a caller,
    /// and the death of a policy's reaction, a saga run or a scheduled
    /// command that sent it. Every command is, whoever sends it: an
    /// aggregate's, and a decision's on each instance it records on.
    /// Rewrites keep their own check (`InvariantBroken`).
    ///
    /// Without it, as upstream's runtime, a host calls an invariant only
    /// when a rewrite refolds an instance.
    #[must_use]
    pub fn enforce_invariants(self) -> HostBuilder {
        self.wired(Wiring::enforce_invariants)
    }

    /// The host, with each of the model's handlers built.
    ///
    /// # Errors
    /// The fault of a factory of the model's handlers, or the model refused
    /// by them.
    pub fn build(self) -> Result<Host, HostError> {
        let rt = new_runtime(self.model.0.clone(), Rc::new(self.wiring), Moment::of(self.start))
            .map_err(Unbuilt::host)?;
        Ok(Host {
            rt,
            services: self.services,
            ids: Cell::new(0),
            driving: Cell::new(false),
            waiting: RefCell::new(Vec::new()),
        })
    }
}

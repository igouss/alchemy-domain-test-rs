//! The model, run in memory: the driver every story runs on.

use crate::context::ContextKey;
use crate::dynamic::{Halt, Key, OperationKey, Val};
#[cfg(any(test, feature = "wasm"))]
use crate::dynamic::{OperationAdapter, OperationRef};
use crate::host::{Caller, Host, QueryError, SendError, SendOptions};
use crate::message::{Defect, Exit};
use crate::model::{Model, Services};
use crate::query::PageOptions;
use crate::runtime::Wiring;
use crate::saga::{Operation, exit_adapter, result_adapter};
use crate::story::{Config, DynStory, Runs, WhiteBox, run_in_memory};
use crate::telemetry::{Meter, SpanContext, Tracer};
use crate::time::Timestamp;
use std::future::{Future, ready};
use std::rc::Rc;
use std::time::Duration;

use super::DriverFuture;
use super::sealed::Drives;

/// A [`Model`] run in memory, as upstream's `Story.make(Model, { layer,
/// stub })` runs it: policies, sagas and views run for real, calls to the
/// stubbed external operations wait until the story answers them, calls to
/// the others run through their adapters while the story records them, and
/// a clock the story controls stamps commands and fires scheduled ones.
///
/// It runs every story, once per order of its concurrent work that can
/// matter, and fails it on anything in that order it does not account for.
/// A story that looks inside the model ([`WhiteBox`]) accounts for every
/// committed event (`then`) and every real external call (`returned`,
/// `failed`, `died`), as upstream's does; one of what a client does and
/// sees ([`BlackBox`](crate::story::BlackBox)) sees neither, as no client
/// does, so the same story holds of the model and of an application's
/// driver. Both fail on a rejection no step asserts, a saga run's death no
/// step asserts, and a stubbed call left unanswered.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// # use alchemy_domain_test::model::DefinitionError;
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let bank = InMemory::new(bank()?).stub::<Score>();
///     let account = Account::at("a-1");
///
///     Story::new()
///         .given(
///             &account,
///             [
///                 AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" },
///                 AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
///             ],
///         )
///         .provide(CurrentActor::Customer("sam"))
///         .when(WithdrawMoney { account_id: "a-1", amount: 30 })
///         .then(&account, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }])
///         .replied(Balance { balance: 70 })
///         .when(WithdrawMoney { account_id: "a-1", amount: 100 })
///         .rejected(WithdrawRejection::InsufficientFunds { balance: 70, requested: 100 })
///         .check_on(&bank);
///     Ok(())
/// }
/// ```
///
/// As a [`Driver`](super::Driver) taken one command at a time (by
/// [`Verify::driver`](crate::verify::Verify::driver)), each session is a
/// fresh [`Host`] of the model, with the same adapters, telemetry and
/// rules. A command is sent to what decides it, by its type (or, for a
/// model defined at run time, its tag), by a [`Caller`] that provides the
/// story's services; then the host settles, so the policies, sagas and
/// scheduled commands it set off have run before the reply is observed.
/// Setting or moving the clock settles too. A query is asked as such a
/// caller. How each ends, as the host says: accepted is `Exit::Success`
/// with the reply, rejected `Exit::Failure` with the rejection (a query's
/// refusal of the caller too); a defect (nothing in the model decides the
/// command, its handler died), a host callback's fault, or what the
/// command set off failing as the host settles (a policy's reaction, a
/// scheduled command or a projection's handler died; a saga run died) is
/// `Exit::Die`, saying what failed.
#[derive(Clone)]
pub struct InMemory {
    model: Model,
    wiring: Rc<Wiring>,
}

impl std::fmt::Debug for InMemory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InMemory").finish_non_exhaustive()
    }
}

impl InMemory {
    /// The model, with no operation stubbed or adapted: a call to an
    /// external operation dies until one is.
    #[must_use]
    pub fn new(model: Model) -> InMemory {
        InMemory { model, wiring: Rc::default() }
    }

    fn wired(mut self, set: impl FnOnce(&mut Wiring)) -> InMemory {
        set(Rc::make_mut(&mut self.wiring));
        self
    }

    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub<O: Operation>(self) -> InMemory {
        self.wired(|wiring| wiring.stub(OperationKey::of::<O>()))
    }

    /// Run an external operation for real, through this adapter. A story
    /// that looks inside the model records each call, and asserts it with
    /// `call`, then `returned` or `failed`.
    #[must_use]
    pub fn adapter<O, F, Fut>(self, adapter: F) -> InMemory
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
    {
        self.wired(|wiring| wiring.adapt(OperationKey::of::<O>(), result_adapter(adapter)))
    }

    /// Like [`adapter`](Self::adapter), for an adapter that can also die
    /// (`Exit::Die`), as a call whose transport breaks does: the policy or
    /// saga run that made the call dies with the defect. Assert it with `died`.
    #[must_use]
    pub fn adapter_exit<O, F, Fut>(self, adapter: F) -> InMemory
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
    {
        self.wired(|wiring| wiring.adapt(OperationKey::of::<O>(), exit_adapter(adapter)))
    }

    /// Fake an external operation of a model defined at run time: each call
    /// to it waits until the story answers it with `succeed`, `fail` or `die`.
    #[must_use]
    #[cfg(any(test, feature = "wasm"))]
    pub(crate) fn stub_operation(self, operation: &OperationRef) -> InMemory {
        self.wired(|wiring| wiring.stub(operation.key.clone()))
    }

    /// Run an external operation of a model defined at run time for real,
    /// through this adapter (see [`OperationAdapter`]).
    #[must_use]
    #[cfg(any(test, feature = "wasm"))]
    pub(crate) fn adapt_operation(
        self,
        operation: &OperationRef,
        adapter: OperationAdapter,
    ) -> InMemory {
        self.wired(|wiring| wiring.adapt(operation.key.clone(), adapter))
    }

    /// Record each run's spans with this tracer: see [`telemetry`](crate::telemetry).
    /// A run records none unless it is given one.
    #[must_use]
    pub fn tracer(self, tracer: impl Tracer + 'static) -> InMemory {
        self.wired(|wiring| wiring.tracer(tracer))
    }

    /// Record each run's metrics with this meter: see [`telemetry`](crate::telemetry).
    /// A run records none unless it is given one.
    #[must_use]
    pub fn meter(self, meter: impl Meter + 'static) -> InMemory {
        self.wired(|wiring| wiring.meter(meter))
    }

    /// Run in this span, which the tracer recorded (upstream's story run
    /// inside the test's span): each span a step starts (a command's send, a
    /// query, a saga run's link to its starter, a rewrite, a compaction)
    /// continues it, rather than starting a trace of its own. Without a
    /// tracer it changes nothing.
    #[must_use]
    pub fn continuing(self, span: SpanContext) -> InMemory {
        self.wired(|wiring| wiring.continuing(span))
    }

    /// Record each run's spans and metrics with one recorder, a
    /// [`Recorder`](crate::telemetry::Recorder) say: its tracer and its meter at once.
    #[must_use]
    pub fn telemetry<T: Tracer + Meter + Clone + 'static>(self, telemetry: T) -> InMemory {
        self.tracer(telemetry.clone()).meter(telemetry)
    }

    /// Hold every command to its aggregates' invariants as it commits: one
    /// whose events would leave an instance breaking an invariant records
    /// nothing, and is a defect (`Spend would leave Purse/p-1 breaking its
    /// invariant 'NeverNegative'`): the `when` that sent it fails, and
    /// a policy's reaction, a saga run or a scheduled command that sent it
    /// dies, which fails the story unless it says so. Every command is,
    /// whoever sends it: an aggregate's, and a decision's on each instance it
    /// records on. History a `given` places is not held to them (a story may
    /// build an illegal state on purpose), and rewrites keep their own check
    /// (`InvariantBroken`). [`Verify`](crate::verify::Verify) holds every
    /// commit to every rule itself, with or without it.
    ///
    /// Without it, as upstream's stories, a story calls an invariant only
    /// when a rewrite refolds an instance.
    #[must_use]
    pub fn enforce_invariants(self) -> InMemory {
        self.wired(Wiring::enforce_invariants)
    }
}

impl InMemory {
    /// What a verification of the model runs with.
    pub(crate) fn config(&self) -> Config {
        Config::of(&self.model, &self.wiring)
    }
}

/// Only the model in memory runs a story that looks inside it.
impl Runs<WhiteBox> for InMemory {}

impl Drives for InMemory {
    type Session = Host;

    fn start(&self) -> DriverFuture<'_, Result<Host, Defect>> {
        let built = Host::builder(self.model.clone())
            .wired(|wiring| *wiring = self.wiring.hosted())
            .build();
        Box::pin(ready(built.map_err(|error| Defect::new(error.to_string()))))
    }

    fn send<'a>(
        &'a self,
        host: &'a mut Host,
        command: &'a Key,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            let options = SendOptions { command_id: None, caller: caller_of(services) };
            let exit = match host.send_keyed(command, value.clone(), options) {
                Ok(Ok(receipt)) => Exit::Success(receipt.reply),
                Ok(Err(rejection)) => Exit::Failure(rejection),
                Err(SendError::CommandIdReused(reused)) => Exit::Failure(Val::new(reused)),
                Err(SendError::NotInModel(why)) => return Exit::Die(Defect::new(why.to_string())),
                Err(SendError::Defect(defect)) => return Exit::Die(defect),
                Err(SendError::Faulted(fault)) => return Exit::Die(fault.defect()),
                Err(SendError::Rejected(never)) => match never {},
            };
            match settle(host, kept).await {
                Ok(()) => exit,
                Err(defect) => Exit::Die(defect),
            }
        })
    }

    fn declares(&self, command: &Key) -> Option<Vec<ContextKey>> {
        Some(self.model.0.context_of(command).to_vec())
    }

    fn query<'a>(
        &'a self,
        host: &'a mut Host,
        query: &'a Key,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        let asked = host.ask_keyed(query, input, page, &caller_of(services));
        Box::pin(ready(match asked {
            Ok(answer) => Exit::Success(answer),
            Err(QueryError::Rejected(rejection)) => Exit::Failure(rejection),
            Err(QueryError::NotInModel(why)) => Exit::Die(Defect::new(why.to_string())),
            Err(QueryError::Defect(defect)) => Exit::Die(defect),
            Err(QueryError::Faulted(fault)) => Exit::Die(fault.defect()),
        }))
    }

    fn set_clock<'a>(
        &'a self,
        host: &'a mut Host,
        at: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            host.set_clock(at).map_err(|moved_back| Defect::new(moved_back.to_string()))?;
            settle(host, kept).await
        })
    }

    fn advance<'a>(
        &'a self,
        host: &'a mut Host,
        by: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            host.advance(by);
            settle(host, kept).await
        })
    }

    /// Run the story on the model, once per order of its concurrent work
    /// that can matter: see [`InMemory`].
    fn run_story<'a>(&'a self, story: &'a DynStory) -> DriverFuture<'a, Result<(), Halt>> {
        Box::pin(run_in_memory(&self.model, &self.wiring, story))
    }
}

/// Who a step calls the host as: a caller that provides the story's services.
fn caller_of(services: &Services) -> Caller {
    Caller { services: services.clone(), parent: None }
}

/// How many failures and saga deaths the host kept before a step.
struct Kept {
    failures: usize,
    deaths: usize,
}

impl Kept {
    fn of(host: &Host) -> Kept {
        Kept { failures: host.failures().len(), deaths: host.deaths().len() }
    }
}

/// Run what a step set off until the host is idle: the defect, when it did
/// not settle, or when what ran since `kept` failed.
async fn settle(host: &Host, kept: Kept) -> Result<(), Defect> {
    host.settle().await.map_err(|error| Defect::new(error.to_string()))?;
    if let Some(failure) = host.failures().get(kept.failures) {
        return Err(Defect::new(format!("what it set off failed: {failure}")));
    }
    if let Some(death) = host.deaths().get(kept.deaths) {
        return Err(Defect::new(format!(
            "what it set off failed: saga {} run {} died with {}",
            death.saga, death.key, death.defect
        )));
    }
    Ok(())
}

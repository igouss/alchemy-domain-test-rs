//! Sagas and external systems. A [`Saga`] is a process with steps and
//! waits, keyed by what it is about; a policy or another saga starts one and
//! holds its [`Run`], and a run waits for [`Signal`]s. An [`Operation`] is one
//! operation of an external system, which policies and sagas call.
//!
//! # Examples
//!
//! A run that moves money between two accounts, and puts it back should a
//! later step fail:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::{Account, AccountEvent, CreditTransfer, CurrentActor, DebitTransfer};
//! # use bank_domain::{RefundTransfer, TransferInput, TransferRefused};
//! use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
//!
//! #[derive(Debug, Saga)]
//! #[saga(input = TransferInput, rejection = TransferRefused)]
//! struct MoveMoney;
//!
//! impl Executes<MoveMoney> for MoveMoney {
//!     async fn run(&self, cx: Effects, key: String, input: TransferInput) -> Result<(), TransferRefused> {
//!         let TransferInput { from, to, amount, requested_by, .. } = input;
//!         let transfer_id = key;
//!         let debit = DebitTransfer { account_id: from.clone(), transfer_id: transfer_id.clone(), amount, requested_by };
//!         cx.send(debit).await.map_err(TransferRefused::Debit)?;
//!         let refund = RefundTransfer { account_id: from, transfer_id: transfer_id.clone(), amount };
//!         cx.compensate(move |cx| async move {
//!             let Ok(_) = cx.send(refund).await;
//!         })
//!         .await;
//!         let credit = CreditTransfer { account_id: to, transfer_id, amount };
//!         cx.send(credit).await.map_err(|_| TransferRefused::DestinationClosed)?;
//!         Ok(())
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let bank = Model::builder("Bank").aggregate(Account).saga(MoveMoney, |_| MoveMoney).build()?;
//!     let (from, to) = (Account::at("a-1"), Account::at("a-2"));
//!     let requested_by = CurrentActor::Customer("sam");
//!     Story::new()
//!         .given(&from, [
//!             AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" },
//!             AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 },
//!         ])
//!         .given(&to, [AccountEvent::AccountOpened { customer_id: "kim", owner: "kim", tax_id: "tax-kim" }])
//!         .start(MoveMoney, "t-9", TransferInput { from: "a-1", to: "a-2", amount: 20, requested_by, needs_approval: false })
//!         .then(&from, [AccountEvent::TransferDebited { transfer_id: "t-9", amount: 20, balance_after: 30 }])
//!         .then(&to, [AccountEvent::TransferCredited { transfer_id: "t-9", amount: 20, balance_after: 20 }])
//!         .saga(MoveMoney, "t-9", SagaStatus::Completed(()))
//!         .check_on(&InMemory::new(bank));
//!     Ok(())
//! }
//! ```

#[cfg(feature = "wasm")]
mod binding;

use crate::Block;
use crate::Effects;
use crate::block::Name;
use crate::dynamic::{
    Fault, OperationAdapter, OperationKey, OperationRef, SagaHandler, SagaSpec, Val,
};
use crate::message::{short_type_name, typed};
use crate::resources::Resources;
use crate::runtime::{RunKey, SagaEntry, SagaOutcome, SignalKey, die};
use crate::{Defect, Exit, Message};
use std::any::TypeId;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

/// Declares a [`Saga`](trait@Saga) as `#[saga(..)]` says: its `input`,
/// `output` and `rejection`, `()`, `()` and [`Infallible`](std::convert::Infallible)
/// unless it says; and its `name`, the type's unless it says, as its [`Block`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::saga::Saga;
/// /// Settles a payment, answering with what it settled.
/// #[derive(Debug, Saga)]
/// #[saga(input = String, output = i64)]
/// struct Settle;
///
/// assert_eq!(Settle::NAME, "Settle");
/// ```
///
/// It declares each once:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::saga::Saga;
/// #[derive(Debug, Saga)]
/// #[saga(input = String, input = u8)]
/// struct Settle;
/// ```
///
/// A rejection it does not have is left out, not written as its default
/// (`rejection = Infallible` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::saga::Saga;
/// # use std::convert::Infallible;
/// #[derive(Debug, Saga)]
/// #[saga(input = String, rejection = Infallible)]
/// struct Settle;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Saga;

/// Declares a [`Signal`](trait@Signal) as `#[signal(..)]` says: the `value`
/// it is completed with, `()` unless it says; and its `name`, the type's
/// unless it says, as its [`Block`].
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::saga::Signal;
/// /// Whether a reviewer approves.
/// #[derive(Debug, Signal)]
/// #[signal(value = bool)]
/// struct Approval;
///
/// assert_eq!(Approval::NAME, "Approval");
/// ```
///
/// It declares its value and its name, nothing else:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::saga::Signal;
/// #[derive(Debug, Signal)]
/// #[signal(output = bool)]
/// struct Approval;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Signal;

/// What a saga declares: a process with steps and waits, keyed by what it
/// is about, its input, its output and how a run is refused (upstream's
/// `Saga.make`). Starting it again with the same key is the same run. A
/// saga is a unit type, `struct Transfer;`, named by its value:
/// `cx.start(Transfer, key, input)`, `.saga(Transfer, key, expected)`.
///
/// What a run does is another type, as upstream's `toLayer` is another
/// value: one that [`Executes`] it, which holds what a run keeps, registered
/// with [`ModelBuilder::saga`](crate::model::ModelBuilder::saga).
///
/// [`#[derive(Saga)]`](macro@Saga) declares it from what differs from the
/// defaults. See [the module's example](crate::saga#examples).
pub trait Saga: Block + Sized + 'static {
    /// What a run is started with, besides its key.
    type Input: Message;
    /// What a run that completes ends with.
    type Output: Message;
    /// Every way a run is refused: an enum, or [`Infallible`](std::convert::Infallible).
    type Rejection: Message;
}

/// A model's implementation of the saga `S`: what each of its runs does.
/// Each run of the model builds its own, so what it holds (a store, a
/// lease) is that run's.
///
/// A run is given its key, its input and what this value holds, and
/// nothing of what started it (a story, a policy, a saga or a host), as
/// upstream's run is given what its Layer holds: a command it sends that
/// declares a request context dies, as a policy's does, unless the run gives
/// it, `cx.with(CurrentActor::System("transfers"))`.
/// See [the module's example](crate::saga#examples).
pub trait Executes<S: Saga>: 'static {
    /// Do what one run of `S` under `key` does, from `input`, acting through `cx`.
    fn run(
        &self,
        cx: Effects,
        key: String,
        input: S::Input,
    ) -> impl Future<Output = Result<S::Output, S::Rejection>>;
}

/// Something a saga run waits for, completed from outside with a value:
/// [`#[derive(Signal)]`](macro@Signal) declares it.
/// See [the derive's example](derive@crate::saga::Signal#examples).
pub trait Signal: Block + 'static {
    /// What the signal is completed with, which the run waiting on it receives.
    type Value: Message;
}

/// Where a saga run is (upstream's `Saga.Status`).
/// See [the module's example](crate::saga#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SagaStatus<O, R> {
    /// No run was ever started under the key.
    NotStarted,
    /// The run started and has not ended: it may wait on a signal, a sleep or a call.
    Running,
    /// The run ended with its output.
    Completed(O),
    /// The run ended refused, with its rejection.
    Rejected(R),
    /// The run was interrupted ([`Run::interrupt`]): it stopped where it
    /// waited.
    Interrupted,
    /// The run died of a defect: a call that died, say.
    Died(Defect),
}

/// What a wait in a saga run answers once the run is interrupted (upstream's
/// interruption, where a run is stopped where it waits): a typed saga's wait
/// ends the run there, and a model defined at run time is told, to stop
/// where it waits before it ends interrupted. Either way the run's
/// compensations ([`Effects::compensate`]) run before it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Interrupted;

impl fmt::Display for Interrupted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the saga run was interrupted")
    }
}

impl std::error::Error for Interrupted {}

/// Where a `saga` step expects a run to be: a status, or `Died` with any defect (upstream's
/// `{ _tag: "Died" }`). A status converts. See [a run that
/// dies](crate::aggregate::Refused#examples).
#[derive(Clone, PartialEq, Eq)]
pub enum SagaExpected<O, R> {
    /// At exactly this status: a died run's defect must read the same.
    Is(SagaStatus<O, R>),
    /// The run died, with whatever defect.
    Died,
}

impl<O: PartialEq, R: PartialEq> SagaExpected<O, R> {
    pub(crate) fn matches(&self, actual: &SagaStatus<O, R>) -> bool {
        match self {
            SagaExpected::Is(status) => status == actual,
            SagaExpected::Died => matches!(actual, SagaStatus::Died(_)),
        }
    }
}

impl<O, R> SagaExpected<O, R> {
    pub(crate) fn tag(&self) -> &'static str {
        match self {
            SagaExpected::Is(SagaStatus::NotStarted) => "NotStarted",
            SagaExpected::Is(SagaStatus::Running) => "Running",
            SagaExpected::Is(SagaStatus::Completed(_)) => "Completed",
            SagaExpected::Is(SagaStatus::Rejected(_)) => "Rejected",
            SagaExpected::Is(SagaStatus::Interrupted) => "Interrupted",
            SagaExpected::Is(SagaStatus::Died(_)) | SagaExpected::Died => "Died",
        }
    }
}

impl<O, R> SagaExpected<O, R> {
    pub(crate) fn written(
        &self,
        output: impl FnOnce(&O) -> String,
        rejection: impl FnOnce(&R) -> String,
    ) -> String {
        match self {
            SagaExpected::Is(SagaStatus::Completed(value)) => {
                format!("Completed({})", output(value))
            }
            SagaExpected::Is(SagaStatus::Rejected(value)) => {
                format!("Rejected({})", rejection(value))
            }
            SagaExpected::Is(SagaStatus::Died(defect)) => format!("Died({defect:?})"),
            other => other.tag().to_string(),
        }
    }
}

impl<O, R> From<SagaStatus<O, R>> for SagaExpected<O, R> {
    fn from(status: SagaStatus<O, R>) -> SagaExpected<O, R> {
        SagaExpected::Is(status)
    }
}

impl<O: fmt::Debug, R: fmt::Debug> fmt::Debug for SagaExpected<O, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SagaExpected::Is(status) => status.fmt(f),
            SagaExpected::Died => f.write_str("Died"),
        }
    }
}

/// One operation of an external system: the value is its arguments.
/// See [`Policy`'s example](trait@crate::Policy#examples), which calls one.
pub trait Operation: Message {
    /// The system: `FraudCheck`.
    const SYSTEM: &'static str;
    /// The operation: `score`.
    const NAME: &'static str;
    /// What the system answers a call with when it succeeds.
    type Output: Message;
    /// The error the system refuses with: an enum, or [`Infallible`](std::convert::Infallible).
    type Error: Message;
}

pub(crate) fn operation_ref<O: Operation>() -> OperationRef {
    OperationRef { key: OperationKey::of::<O>(), shown: Name::of_static(short_type_name::<O>()) }
}

pub(crate) fn exit_adapter<O, F, Fut>(adapter: F) -> OperationAdapter
where
    O: Operation,
    F: Fn(O) -> Fut + 'static,
    Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
{
    OperationAdapter::new(move |args: Val| {
        let call = args.downcast_ref::<O>().cloned().map(&adapter);
        async move {
            let Some(call) = call else {
                let shown = short_type_name::<O>();
                return Ok(Exit::Die(Defect::new(format!(
                    "{shown} was called with arguments of another type"
                ))));
            };
            Ok(call.await.erased())
        }
    })
}

pub(crate) fn result_adapter<O, F, Fut>(adapter: F) -> OperationAdapter
where
    O: Operation,
    F: Fn(O) -> Fut + 'static,
    Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
{
    exit_adapter::<O, _, _>(move |operation| {
        let call = adapter(operation);
        async move { Exit::from(call.await) }
    })
}

/// One run of a saga, as a policy or another saga holds it. From [`Effects::start`] or
/// [`Effects::saga`]. See [the module's example](crate::saga#examples).
pub struct Run<S: Saga> {
    cx: Effects,
    key: String,
    saga: PhantomData<fn() -> S>,
}

impl<S: Saga> Clone for Run<S> {
    fn clone(&self) -> Self {
        Run { cx: self.cx.clone(), key: self.key.clone(), saga: PhantomData }
    }
}

impl<S: Saga> fmt::Debug for Run<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Run({}/{})", S::NAME, self.key)
    }
}

impl<S: Saga> Run<S> {
    pub(crate) fn new(cx: Effects, key: String) -> Run<S> {
        Run { cx, key, saga: PhantomData }
    }

    /// The key the run was started under: what the run is about.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Where the run is now.
    #[must_use]
    pub fn status(&self) -> SagaStatus<S::Output, S::Rejection> {
        self.cx.read_run(&self.run(), saga_status::<S>)
    }

    /// Complete the signal `G` the run waits for, or will: upstream's `run.signal`.
    pub fn signal<G: Signal>(&self, _: G, value: G::Value) {
        let signal = SignalKey { run: self.run(), signal: Name::of_static(G::NAME) };
        self.cx.signal_run(signal, Val::new(value));
    }

    /// Stop the run (upstream's `run.interrupt`): it stops where it waits,
    /// or at its next wait, and ends [`SagaStatus::Interrupted`]. A run not
    /// started, or already ended, is left as it is.
    pub fn interrupt(&self) {
        self.cx.interrupt_run(&self.run());
    }

    /// Wait for the run to end: its output, or its rejection. A run that is
    /// not started yet is waited for too, as upstream's `result` polls until
    /// the run completes; a run that dies ends the waiting task with its
    /// defect, and one interrupted ends it interrupted (a saga run waiting
    /// for it is interrupted too).
    /// A run can wait on the story for a long time, so a policy that waits on
    /// one waits as long.
    ///
    /// # Errors
    /// The rejection the run ended with.
    pub async fn result(&self) -> Result<S::Output, S::Rejection> {
        let ended = self.cx.run_ended(&self.run()).await;
        match saga_ended::<S>(&self.cx.uninterrupted(ended).await) {
            Ok(ended) => ended,
            Err(fault) => die(self.cx.runtime(), fault.to_string()).await,
        }
    }

    fn run(&self) -> RunKey {
        RunKey::new(S::NAME, self.key.clone())
    }
}

pub(crate) fn saga_status<S: Saga>(run: Option<&SagaEntry>) -> SagaStatus<S::Output, S::Rejection> {
    status_of(run, saga_ended::<S>)
}

fn status_of<O, R>(
    run: Option<&SagaEntry>,
    ended: impl FnOnce(&Result<Val, Val>) -> Result<Result<O, R>, Fault>,
) -> SagaStatus<O, R> {
    match run {
        None | Some(SagaEntry::Unstarted { .. }) => SagaStatus::NotStarted,
        Some(SagaEntry::Running { .. }) => SagaStatus::Running,
        Some(SagaEntry::Finished(SagaOutcome::Ended(result))) => match ended(result) {
            Ok(Ok(output)) => SagaStatus::Completed(output),
            Ok(Err(rejection)) => SagaStatus::Rejected(rejection),
            Err(fault) => SagaStatus::Died(Defect::new(fault.to_string())),
        },
        Some(SagaEntry::Finished(SagaOutcome::Interrupted)) => SagaStatus::Interrupted,
        Some(SagaEntry::Finished(SagaOutcome::Died(defect))) => SagaStatus::Died(defect.clone()),
    }
}

/// The values cross the runtime untyped: one of another type is a fault, as any value a typed
/// handler reads back is.
pub(crate) fn saga_ended<S: Saga>(
    ended: &Result<Val, Val>,
) -> Result<Result<S::Output, S::Rejection>, Fault> {
    Ok(match ended {
        Ok(output) => Ok(typed::<S::Output>(output, "a saga's output")?.clone()),
        Err(rejection) => Err(typed::<S::Rejection>(rejection, "a saga's rejection")?.clone()),
    })
}

pub(crate) fn saga_spec<S: Saga, H: Executes<S>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> SagaSpec {
    let spec = SagaSpec::new(S::NAME, move |resources| {
        let saga = Rc::new(make(resources));
        let handler: SagaHandler = Rc::new(move |cx: Effects, key: String, input: Val| {
            let saga = saga.clone();
            Box::pin(async move {
                let Some(input) = input.downcast_ref::<S::Input>().cloned() else {
                    let why = format!("{} was started with another input type", S::NAME);
                    return die(cx.runtime(), why).await;
                };
                Executes::<S>::run(&*saga, cx, key, input).await.map(Val::new).map_err(Val::new)
            })
        });
        Ok(handler)
    });
    SagaSpec { ty: Some(TypeId::of::<S>()), ..spec }
}

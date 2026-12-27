//! A verification as it is set up: the commands its sequences are made of, and its bounds.

use super::contexts::Contexts;
use super::search::{Bounds, Verifiable};
use super::{LockMode, NotVerified, Report};
use crate::Command;
use crate::InMemory;
use crate::RequestContext;
use crate::Timestamp;
use crate::dynamic::{OperationKey, Val};
use crate::runtime::block_on;
use crate::saga::Operation;
use crate::story::{Config, Sending};
use std::borrow::Borrow;
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

/// A command callers can send: one letter of the sequences `Verify` runs.
/// Two are the same when they send the same command (of the same type, and
/// equal) at the same time, or both on the search's clock.
/// See [`Verify`'s example](crate::Verify#examples).
#[derive(Clone)]
pub struct Action {
    pub(super) sending: Sending,
    /// When to send it: `None` on the search's clock as it is.
    pub(super) at: Option<Timestamp>,
}

/// A command callers can send, for [`Verify::commands`], as in [`Verify`'s
/// example](crate::Verify#examples).
#[must_use]
pub fn act<C: Command>(command: C) -> Action {
    Action { sending: Sending::of(command), at: None }
}

impl Action {
    /// Send it at `at`: the search moves its clock there first (a
    /// `.clock(..)` step in the story), and lets what falls due by then run.
    /// A time the search's clock is already past is not gone back to: the
    /// command is sent at the clock's time.
    #[must_use]
    pub fn at(self, at: Timestamp) -> Action {
        Action { at: Some(at), ..self }
    }
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.sending, f)?;
        match &self.at {
            Some(at) => write!(f, " at {at}"),
            None => Ok(()),
        }
    }
}

impl PartialEq for Action {
    fn eq(&self, other: &Action) -> bool {
        self.sending.command == other.sending.command && self.at == other.at
    }
}

/// Verifies a model's rules ([`Verify::new`]), or a system behind a
/// driver ([`Verify::driver`]): it runs every sequence of up to `depth`
/// commands, by increasing length, then seeded random walks, and looks for
/// one that breaks what it must keep.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::vault::Sealed;
/// # use alchemy_domain_test::verify::{Action, Injected, LockMode, RepeatedCall, Standing};
/// # use bank_domain::*;
/// /// What Sam can do: the letters of every sequence the search runs.
/// #[story]
/// fn sams_commands() -> Vec<Action> {
///     vec![
///         act(RegisterCustomer {
///             customer_id: "sam",
///             name: "sam",
///             username: "sam",
///             tax_id: "tax-sam",
///         }),
///         act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
///         act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
///         act(SetAddress { customer_id: "sam", address: Sealed::plain("sam", "1 Main St") }),
///         act(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 }),
///         // A day's withdrawals of 50,000 or more are scored (FraudReview): the answers.
///         act(WithdrawMoney { account_id: "a-1", amount: 60_000 }),
///         act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 30 }),
///     ]
/// }
///
/// #[story]
/// fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let bank = InMemory::new(bank()?).stub::<Score>().stub::<Refund>();
/// #   let lock = std::env::temp_dir().join(format!("bank-{}.verify.lock", std::process::id()));
///
///     let report = Verify::new(&bank)
///         .provide(CurrentActor::Customer("sam"))
///         .commands(sams_commands())
///         .answers::<Score>([Ok(Scored { risk: 0.1 }), Ok(Scored { risk: 0.95 })])
///         // A settlement before the account opens is refunded.
///         .answers::<Refund>([Ok(Refunded { refund_id: "re-1" })])
///         // Every rule as it is now, which a later run that weakens one fails against.
///         .lock_with(&lock, LockMode::Update) // a file kept with the tests
///         .run()?;
/// #   std::fs::remove_file(&lock)?;
///     // Checked in every sequence run.
///     let overdrawn = report.rules().iter().find(|rule| {
///         rule.id().is_some_and(|id| id.to_string() == "Account.NeverOverdrawn")
///     });
///     assert_eq!(overdrawn.map(alchemy_domain_test::verify::Rule::standing), Some(Standing::Checked));
///     // Each sequence ran with upstream's faults, on unless turned off. A policy's delivery that
///     // called a system comes again and calls it again: each call has to be safe to repeat.
///     assert_eq!(report.faults(), [Injected::Redeliver, Injected::Reorder]);
///     let repeated = report.repeated().iter();
///     let repeated = repeated.map(|RepeatedCall { system, policy, .. }| (system.as_str(), policy.as_str()));
///     assert!(repeated.eq([("Payments", "SettlementRefund"), ("FraudCheck", "FraudReview")]));
///     Ok(())
/// }
/// ```
#[must_use = "nothing is verified until it is run: end it with .check()"]
#[derive(Debug)]
pub struct Verify<Of = OfModel> {
    pub(super) preamble: Vec<Action>,
    pub(super) actions: Vec<Action>,
    pub(super) bounds: Bounds,
    pub(super) of: Of,
}

/// Whether a model verification holds its rules against a lock file, and in what mode.
#[derive(Clone, Debug)]
pub(super) enum LockSetting {
    Disabled,
    Enabled { file: PathBuf, mode: Option<LockMode> },
}

pub(super) struct GivenSeed {
    pub(super) stream: crate::story::StreamId,
    pub(super) events: Vec<Val>,
}

/// What a verification of a model's rules is given besides its commands.
/// See [`Verify`'s example](crate::Verify#examples).
pub struct OfModel {
    pub(super) config: Config,
    pub(super) given: Vec<GivenSeed>,
    pub(super) answers: HashMap<OperationKey, Vec<Result<Val, Val>>>,
    pub(super) contexts: Contexts,
    pub(super) lock: LockSetting,
    pub(super) faults: Faults,
}

/// The ways delivery goes wrong that a model's sequences are run with.
#[derive(Clone, Copy, Debug)]
pub(super) struct Faults {
    pub(super) redeliver: bool,
    pub(super) reorder: bool,
}

/// Each, unless turned off, as upstream's.
const FAULTS: Faults = Faults { redeliver: true, reorder: true };

impl Faults {
    /// Those on, in upstream's order.
    pub(super) fn on(self) -> Vec<Injected> {
        [(self.redeliver, Injected::Redeliver), (self.reorder, Injected::Reorder)]
            .into_iter()
            .filter_map(|(on, fault)| on.then_some(fault))
            .collect()
    }
}

/// A fault injected into a model's sequences (upstream's `faults`), as
/// [`Report::faults`](super::Report::faults) lists them. See [`Verify`'s example](crate::Verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Injected {
    /// A policy's delivery that called an external system or had a command refused came again:
    /// [`Verify::redeliver`].
    Redeliver,
    /// Each reaction also ran behind the others that waited with it: [`Verify::reorder`].
    Reorder,
}

impl Injected {
    /// As the report's last line says it ran, in upstream's words.
    pub(super) fn phrase(self) -> &'static str {
        match self {
            Injected::Redeliver => "each event delivered twice",
            Injected::Reorder => "each reaction also run behind the others that wait",
        }
    }
}

impl fmt::Debug for OfModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfModel").finish_non_exhaustive()
    }
}

impl<Of> Verify<Of> {
    /// Baseline commands executed in order on every fresh run before searching
    /// sequences of [`commands`](Self::commands) or running [`run_trace`](Self::run_trace).
    ///
    /// Every invariant, transition, and relation is checked across the preamble
    /// just as on searched commands, and any counterexample story includes the
    /// preamble steps so it runs standalone.
    pub fn preamble(mut self, actions: impl IntoIterator<Item = Action>) -> Self {
        self.preamble.extend(actions);
        self
    }

    /// The commands callers can send: a sequence is made of these. A command
    /// sent `at` a time ([`Action::at`]) moves the clock there first (on a
    /// driver's system and its reference), unless the sequence's clock is
    /// there or past it already: it only moves forward. A driver that cannot
    /// set its clock dies there.
    pub fn commands(mut self, actions: impl IntoIterator<Item = Action>) -> Self {
        self.actions.extend(actions);
        self
    }

    /// The most commands in a sequence that is run with every other. Default 2.
    pub fn depth(mut self, depth: usize) -> Self {
        self.bounds.depth = depth;
        self
    }

    /// The most sequences of up to `depth` commands to run before
    /// stopping. Default 100000. Walks, and the runs that shrink what a
    /// walk found, are not counted against it.
    pub fn budget(mut self, budget: usize) -> Self {
        self.bounds.budget = budget;
        self
    }

    /// Longer sequences to run after every short one, each a walk of
    /// commands picked at random (and of a model's answers and orders).
    /// Default: 200 of 12 commands. `walks(0, _)` runs none.
    pub fn walks(mut self, count: usize, length: usize) -> Self {
        self.bounds.walks = count;
        self.bounds.walk_length = length;
        self
    }

    /// The seed of the walks: the same seed picks the same walks.
    pub fn seed(mut self, seed: u64) -> Self {
        self.bounds.seed = seed;
        self
    }
}

impl<Of: Verifiable> Verify<Of> {
    /// Verify, awaiting whatever the story's adapters, or the drivers, await.
    ///
    /// # Errors
    /// What a sequence breaks, or what of the check was not done.
    pub async fn run_async(self) -> Result<Report, NotVerified> {
        Of::verify(self).await
    }

    /// Verify on this thread.
    ///
    /// # Errors
    /// As [`run_async`](Self::run_async).
    pub fn run(self) -> Result<Report, NotVerified> {
        block_on(self.run_async())
    }

    /// Verify on this thread, and panic with the report if it is not verified.
    ///
    /// # Panics
    /// When it is not verified.
    #[track_caller]
    pub fn check(self) {
        if let Err(not) = self.run() {
            panic!("\n{not}\n");
        }
    }

    /// Run one explicit sequence of commands against this verification setup,
    /// awaiting whatever the story's adapters or drivers await. Accepts owned
    /// iterators (`Vec<Action>`) or borrowed slices (`&[Action]` / `&Vec<Action>`).
    ///
    /// Unlike [`run_async`](Self::run_async), this borrows `&self` so a
    /// property test, fuzzer, or custom harness can configure `Verify` once
    /// and execute many generated traces against it.
    ///
    /// # Errors
    /// What the trace breaks, or what of the check was not done.
    pub async fn run_trace_async(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
    ) -> Result<Report, NotVerified> {
        let actions: Vec<Action> = actions.into_iter().map(|a| a.borrow().clone()).collect();
        Of::verify_trace(self, &actions).await
    }

    /// Run one explicit sequence of commands on this thread. Accepts owned
    /// iterators (`Vec<Action>`) or borrowed slices (`&[Action]` / `&Vec<Action>`).
    ///
    /// # Errors
    /// As [`run_trace_async`](Self::run_trace_async).
    pub fn run_trace(
        &self,
        actions: impl IntoIterator<Item = impl Borrow<Action>>,
    ) -> Result<Report, NotVerified> {
        block_on(self.run_trace_async(actions))
    }

    /// Run one explicit sequence of commands on this thread, and panic with
    /// the report if any rule is broken. Accepts owned iterators (`Vec<Action>`)
    /// or borrowed slices (`&[Action]` / `&Vec<Action>`).
    ///
    /// # Panics
    /// When the trace breaks a rule or cannot run.
    #[track_caller]
    pub fn check_trace(&self, actions: impl IntoIterator<Item = impl Borrow<Action>>) {
        if let Err(not) = self.run_trace(actions) {
            panic!("\n{not}\n");
        }
    }
}

impl Verify {
    /// Verify the model the driver runs in memory, with its stubs, adapters and rules.
    pub fn new(model: &InMemory) -> Verify {
        Verify {
            preamble: Vec::new(),
            actions: Vec::new(),
            bounds: Bounds::default(),
            of: OfModel {
                config: model.config(),
                given: Vec::new(),
                answers: HashMap::new(),
                contexts: Contexts::default(),
                lock: LockSetting::Disabled,
                faults: FAULTS,
            },
        }
    }

    /// Seed baseline history on an aggregate instance before each run,
    /// mirroring [`Story::given`](crate::Story::given): events fold into state,
    /// views, and projections without triggering policies, are checked against
    /// every aggregate invariant, model invariant, and relation, and render as
    /// `.given(..)` in counterexample stories.
    pub fn given<A: crate::Aggregate>(
        mut self,
        instance: impl Borrow<crate::aggregate::Ref<A>>,
        events: impl IntoIterator<Item = A::Event>,
    ) -> Self {
        let stream = crate::story::StreamId::of(instance.borrow());
        let events = events.into_iter().map(Val::new).collect();
        self.of.given.push(GivenSeed { stream, events });
        self
    }

    /// Every answer a stubbed operation may give: each call to it is tried with each.
    pub fn answers<O: Operation>(
        mut self,
        answers: impl IntoIterator<Item = Result<O::Output, O::Error>>,
    ) -> Self {
        let list = self.of.answers.entry(OperationKey::of::<O>()).or_default();
        list.extend(answers.into_iter().map(|answer| answer.map(Val::new).map_err(Val::new)));
        self
    }

    /// A value of a request context to send commands with: each act whose
    /// command declares the context is tried with each value given of it,
    /// and the story of a sequence provides the ones it was sent with before
    /// it, as one value: one alone, or their tuple.
    pub fn provide<T: RequestContext>(mut self, value: T) -> Self {
        self.of.contexts.add(value);
        self
    }

    /// A file that keeps each rule as it is, so that none is taken out or made
    /// to say less without the verification failing: see [`LockMode`]. A
    /// relative path is from where `cargo test` runs: the crate's directory.
    /// Uses [`LockMode::from_env`]; to specify the mode explicitly, use
    /// [`lock_with`](Self::lock_with).
    pub fn lock(mut self, file: impl Into<PathBuf>) -> Self {
        self.of.lock = LockSetting::Enabled { file: file.into(), mode: None };
        self
    }

    /// Like [`lock`](Self::lock), treating the lock file in `mode` instead of
    /// reading the environment.
    pub fn lock_with(mut self, file: impl Into<PathBuf>, mode: LockMode) -> Self {
        self.of.lock = LockSetting::Enabled { file: file.into(), mode: Some(mode) };
        self
    }

    /// Whether every sequence of the search also runs each reaction behind the others that wait
    /// with it (a walk picks among what is ready at random either way). A model's reactions
    /// that are ready at once (policies' deliveries, saga steps, scheduled commands) run in no
    /// promised order, whatever order the model lists them in: when the one run first
    /// conflicts with one that waited beside it (one writes what the other reads or writes),
    /// the sequence is run again with it behind them all, once for each command sent and each
    /// move of the clock. On unless turned off, as upstream's `faults.reorder`.
    pub fn reorder(mut self, on: bool) -> Self {
        self.of.faults.reorder = on;
        self
    }

    /// Whether a policy's delivery of an event comes again, as delivery at least once may: one
    /// that called an external system or had a command refused is run again once it ends,
    /// behind what else waits, and sends its commands under the same ids, so what it sent and
    /// was taken is taken once. What it calls again is in [`Report::repeated`](super::Report::repeated):
    /// each call has to be safe to repeat. On unless turned off, as upstream's `faults.redeliver`.
    pub fn redeliver(mut self, on: bool) -> Self {
        self.of.faults.redeliver = on;
        self
    }
}

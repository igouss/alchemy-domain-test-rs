//! Verifies a model's rules: runs every sequence of a few commands, with
//! every answer an external system may give, then longer random walks, and
//! looks for one that breaks a rule.
//!
//! A story checks one example. A rule says what is always true: an
//! aggregate's `invariants` and `transitions`, and a model's `invariant`,
//! `relation`, `eventually` and `sometimes`. The search looks for every rule:
//! a failure prints each rule broken with the shortest sequence found that
//! breaks it, as the steps of a story, which paste into a
//! [`#[story]`](macro@crate::story::story) and run (see [`ScriptStep`](crate::story::ScriptStep)).
//!
//! An aggregate's invariants and transitions are `Proved` when a prover
//! given with [`Verify::prove`] proves them for every command, from every
//! state the invariants allow, and every command leaves a state its type
//! allows; the others are `Checked` in the sequences run. Without a prover
//! nothing is proved.
//!
//! The model's code panicking in a sequence (an overflow, say) breaks "the
//! model's code never dies", with that sequence as the story. The search
//! catches the panic around the one sequence, on a runtime of its own, and
//! stops; under `panic = "abort"` there is nothing to catch, and the panic
//! aborts the process, as it does a story.

use crate::aggregate::Command;
use crate::driver::InMemory;
use crate::dynamic::{OperationKey, Val};
use crate::model::Services;
use crate::runtime::block_on;
use crate::saga::Operation;
use crate::story::{Config, Sending};
use crate::time::Timestamp;
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

mod driver;
mod lock;
pub mod prover;
mod report;
mod rule_id;
mod rules;
mod run;
mod search;
#[cfg(test)]
mod tests;
mod trace;

pub use driver::{
    Answered, Breach, DriverReport, Held, NoReference, OfDriver, Property, PropertyReport,
    Reference,
};
pub use lock::LockMode;
pub use report::{ModelProperty, NotVerified, Report, Rule, RuleKind, Standing, Stopped};
pub use rule_id::RuleId;
pub use search::Found;

use prover::{ContextType, Meaning, Prover};
use search::{Bounds, Verifiable};

/// A command callers can send: one letter of the sequences `Verify` runs.
/// Two are the same when they send the same command (of the same type, and
/// equal) at the same time, or both on the search's clock.
#[derive(Clone)]
pub struct Action {
    sending: Sending,
    /// When to send it: `None` on the search's clock as it is.
    at: Option<Timestamp>,
}

/// A command callers can send, for [`Verify::commands`].
pub fn act<C: Command>(command: C) -> Action {
    Action { sending: Sending::of(command), at: None }
}

impl Action {
    /// Send it at `at`: the search moves its clock there first (a
    /// `.clock(..)` step in the story), and lets what falls due by then run.
    /// A time the search's clock is already past is not gone back to: the
    /// command is sent at the clock's time. A prover's counterexample is sent
    /// at the time it broke the rule.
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

/// What a command that dies does to a verification: one a prover finds
/// dying (an overflow, say) from a state the invariants allow, on inputs the
/// real code confirms. A death a sequence the search runs reaches fails the
/// verification whatever this says: the model's code never dies is broken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Deaths {
    /// Shown in the report, with its counterexample as story steps, and not
    /// failing the verification by itself: upstream's `Verify`, which takes
    /// a handler that dies as keeping every rule.
    #[default]
    Shown,
    /// Each fails the verification, as it fails a proof
    /// ([`Proof::proved`](prover::Proof::proved)) and upstream's `Prove`.
    Fail,
}

/// Verifies a model's rules ([`Verify::new`]), or a system behind a
/// driver ([`Verify::driver`]): it runs every sequence of up to `depth`
/// commands, by increasing length, then seeded random walks, and looks for
/// one that breaks what it must keep.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// #[story]
/// fn main() {
///     let bank = InMemory::new(bank()).stub::<Score>().stub::<Refund>();
///
///     Verify::new(&bank)
///         .provide(CurrentActor::Customer("sam"))
///         .commands([
///             act(RegisterCustomer {
///                 customer_id: "sam",
///                 name: "sam",
///                 username: "sam",
///                 tax_id: "tax-sam",
///             }),
///             act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
///             act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
///             act(SetAddress { customer_id: "sam", address: Sealed::plain("sam", "1 Main St") }),
///             act(RecordSettlement { account_id: "a-1", settlement_id: "st-1", amount: 90_000 }),
///             // A day's withdrawals of 50,000 or more are scored (FraudReview): the answers.
///             act(WithdrawMoney { account_id: "a-1", amount: 60_000 }),
///             act(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 30 }),
///         ])
///         .answers::<Score>([Ok(Scored { risk: 0.1 }), Ok(Scored { risk: 0.95 })])
///         // A settlement before the account opens is refunded.
///         .answers::<Refund>([Ok(Refunded { refund_id: "re-1" })])
///         .check();
/// }
/// ```
#[must_use = "nothing is verified until it is run: end it with .check()"]
#[derive(Debug)]
pub struct Verify<Of = OfModel> {
    actions: Vec<Action>,
    bounds: Bounds,
    of: Of,
}

/// What a verification of a model's rules is given besides its commands.
pub struct OfModel {
    config: Rc<Config>,
    /// Every answer each stubbed operation may give: its output, or its error.
    answers: HashMap<OperationKey, Vec<Result<Val, Val>>>,
    services: Services,
    /// The type of each service provided: a proof must vary each one.
    provided: Vec<ContextType>,
    /// Each service provided, as its `Debug` shows it: a story of a
    /// sequence provides it first.
    shown_services: Vec<String>,
    provers: Vec<Box<dyn Prover>>,
    deaths: Deaths,
    require_proved: Vec<RuleId>,
    lock: Option<PathBuf>,
    lock_mode: Option<LockMode>,
}

impl fmt::Debug for OfModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OfModel").finish_non_exhaustive()
    }
}

impl<Of> Verify<Of> {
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
    pub async fn run_async(self) -> Result<Of::Report, NotVerified<Of::Report>> {
        Of::verify(self).await
    }

    /// Verify on this thread: the report, or how it is not verified.
    ///
    /// # Errors
    /// As [`run_async`](Self::run_async).
    pub fn run(self) -> Result<Of::Report, NotVerified<Of::Report>> {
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
}

impl Verify {
    /// Verify the model the driver runs in memory, with its stubs, adapters and rules.
    pub fn new(model: &InMemory) -> Verify {
        Verify {
            actions: Vec::new(),
            bounds: Bounds::default(),
            of: OfModel {
                config: Rc::new(model.config()),
                answers: HashMap::new(),
                services: Services::default(),
                provided: Vec::new(),
                shown_services: Vec::new(),
                provers: Vec::new(),
                deaths: Deaths::Shown,
                require_proved: Vec::new(),
                lock: None,
                lock_mode: None,
            },
        }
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

    /// A service every command is sent with, as a story's `provide`: the
    /// story of a sequence provides it first.
    pub fn provide<T: fmt::Debug + 'static>(mut self, service: T) -> Self {
        self.of.shown_services.push(format!("{service:?}"));
        self.of.services = self.of.services.with(service);
        self.of.provided.push(ContextType::of::<T>());
        self
    }

    /// Prove an aggregate's rules: one that the prover proves for every
    /// command is `Proved`, and still searched. A prover is a
    /// `Prove<A>` of the `alchemy-domain-prove` crate. Call it once per aggregate.
    pub fn prove(mut self, prover: impl Prover + 'static) -> Self {
        self.of.provers.push(Box::new(prover));
        self
    }

    /// What a command a prover finds dying does to the verification:
    /// [`Deaths::Shown`] (the default, as upstream) or [`Deaths::Fail`].
    pub fn deaths(mut self, deaths: Deaths) -> Self {
        self.of.deaths = deaths;
        self
    }

    /// The rules that have to be proved
    /// (`RuleId::new("Account", "NeverOverdrawn")`): one that is only
    /// checked fails the verification.
    pub fn require_proved(mut self, rules: impl IntoIterator<Item = RuleId>) -> Self {
        self.of.require_proved.extend(rules);
        self
    }

    /// A file that keeps each rule as it is, so that none is taken out or made
    /// to say less without the verification failing: see [`LockMode`]. A
    /// relative path is from where `cargo test` runs: the crate's directory.
    /// The mode is [`LockMode::from_env`] unless [`lock_mode`](Self::lock_mode) says otherwise.
    pub fn lock(mut self, file: impl Into<PathBuf>) -> Self {
        self.of.lock = Some(file.into());
        self
    }

    /// How [`lock`](Self::lock) treats its file, in place of the environment's say.
    pub fn lock_mode(mut self, mode: LockMode) -> Self {
        self.of.lock_mode = Some(mode);
        self
    }
}

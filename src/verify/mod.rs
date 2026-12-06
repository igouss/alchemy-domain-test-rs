//! Verifies a model's rules: runs every sequence of a few commands, with
//! every answer an external system may give, then longer random walks, and
//! looks for one that breaks a rule.
//!
//! A story checks one example. A rule says what is always true: an
//! aggregate's `invariants` and `transitions`, and a model's `invariant`,
//! `relation`, `eventually` and `sometimes`. The search looks for every rule:
//! a failure prints each rule broken with the shortest sequence found that
//! breaks it, as the steps of a story: each value in its `Debug` form, which
//! a story may need written as Rust (`.into()` on a string, say).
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
use crate::dynamic::{OperationKey, Val};
use crate::message::{Exit, short_type_name};
use crate::model::Services;
use crate::runtime::block_on;
use crate::saga::Operation;
use crate::story::{Config, Sending, Story};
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

pub use driver::{
    Answered, Breach, DriverReport, DriverVerify, Found, Held, NoReference, Property,
    PropertyReport, Reference,
};
pub use lock::LockMode;
pub use report::{NotVerified, Report, Rule, RuleKind, Standing, Stopped};
pub use rule_id::RuleId;

use prover::{ContextType, Meaning, Prover};
use search::Bounds;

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
    Action {
        sending: Sending::of(command),
        at: None,
    }
}

impl Action {
    /// Send it at `at`: the search moves its clock there first (a
    /// `.clock(..)` step in the story), and lets what falls due by then run.
    /// A time the search's clock is already past is not gone back to: the
    /// command is sent at the clock's time. A prover's counterexample is sent
    /// at the time it broke the rule.
    #[must_use]
    pub fn at(self, at: Timestamp) -> Action {
        Action {
            at: Some(at),
            ..self
        }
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

/// An answer a stubbed operation may give, and the step that gives it.
type Answer = (Rc<str>, Exit<Val, Val>);

/// Verifies the rules of a story's model.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// let story = Story::new(bank()).stub::<Score>();
///
/// Verify::new(&story)
///     .commands([
///         act(DepositMoney { account_id: "a-1".into(), amount: 5000.into() }),
///         // A withdrawal of 1000 or more is scored (FraudScreening): the answers.
///         act(WithdrawMoney { account_id: "a-1".into(), amount: 2000.into() }),
///         act(RequestTransfer {
///             transfer_id: "t-1".into(),
///             from: "a-1".into(),
///             to: "a-2".into(),
///             amount: 30.into(),
///         }),
///     ])
///     .answers::<Score>([Ok(Scored { risk: 10.into() }), Ok(Scored { risk: 95.into() })])
///     .check();
/// ```
#[must_use = "nothing is verified until it is run: end it with .check()"]
pub struct Verify {
    config: Rc<Config>,
    actions: Vec<Action>,
    answers: HashMap<OperationKey, Vec<Answer>>,
    services: Services,
    /// The type of each service provided: a proof must vary each one.
    provided: Vec<ContextType>,
    provers: Vec<Box<dyn Prover>>,
    deaths: Deaths,
    require_proved: Vec<RuleId>,
    lock: Option<PathBuf>,
    lock_mode: Option<LockMode>,
    bounds: Bounds,
}

impl fmt::Debug for Verify {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Verify").finish_non_exhaustive()
    }
}

impl Verify {
    /// Verify the model a story runs, with the story's stubs and adapters.
    pub fn new(story: &Story) -> Verify {
        Verify {
            config: story.config.clone(),
            actions: Vec::new(),
            answers: HashMap::new(),
            services: Services::default(),
            provided: Vec::new(),
            provers: Vec::new(),
            deaths: Deaths::Shown,
            require_proved: Vec::new(),
            lock: None,
            lock_mode: None,
            bounds: Bounds::default(),
        }
    }

    /// The commands callers can send: a sequence is made of these.
    pub fn commands(mut self, actions: impl IntoIterator<Item = Action>) -> Self {
        self.actions.extend(actions);
        self
    }

    /// Every answer a stubbed operation may give: each call to it is tried with each.
    pub fn answers<O: Operation>(
        mut self,
        answers: impl IntoIterator<Item = Result<O::Output, O::Error>>,
    ) -> Self {
        let name = short_type_name::<O>();
        let list = self.answers.entry(OperationKey::of::<O>()).or_default();
        for answer in answers {
            list.push(match answer {
                Ok(value) => (
                    format!(".succeed::<{name}>({value:?})").into(),
                    Exit::Success(Val::new(value)),
                ),
                Err(error) => (
                    format!(".fail::<{name}>({error:?})").into(),
                    Exit::Failure(Val::new(error)),
                ),
            });
        }
        self
    }

    /// A service every command is sent with, as a story's `provide`.
    pub fn provide<T: 'static>(mut self, service: T) -> Self {
        self.services = self.services.with(service);
        self.provided.push(ContextType::of::<T>());
        self
    }

    /// Prove an aggregate's rules: one that the prover proves for every
    /// command is `Proved`, and still searched. A prover is a
    /// `Prove::<A>` of the `alchemy-domain-prove` crate. Call it once per aggregate.
    pub fn prove(mut self, prover: impl Prover + 'static) -> Self {
        self.provers.push(Box::new(prover));
        self
    }

    /// What a command a prover finds dying does to the verification:
    /// [`Deaths::Shown`] (the default, as upstream) or [`Deaths::Fail`].
    pub fn deaths(mut self, deaths: Deaths) -> Self {
        self.deaths = deaths;
        self
    }

    /// The rules that have to be proved
    /// (`RuleId::new("Account", "NeverOverdrawn")`): one that is only
    /// checked fails the verification.
    pub fn require_proved(mut self, rules: impl IntoIterator<Item = RuleId>) -> Self {
        self.require_proved.extend(rules);
        self
    }

    /// A file that keeps each rule as it is, so that none is taken out or made
    /// to say less without the verification failing: see [`LockMode`]. A
    /// relative path is from where `cargo test` runs: the crate's directory.
    /// The mode is [`LockMode::from_env`] unless [`lock_mode`](Self::lock_mode) says otherwise.
    pub fn lock(mut self, file: impl Into<PathBuf>) -> Self {
        self.lock = Some(file.into());
        self
    }

    /// How [`lock`](Self::lock) treats its file, in place of the environment's say.
    pub fn lock_mode(mut self, mode: LockMode) -> Self {
        self.lock_mode = Some(mode);
        self
    }

    /// The most commands in a sequence that is run with every other. Default 2.
    pub fn depth(mut self, depth: usize) -> Self {
        self.bounds.depth = depth;
        self
    }

    /// The most sequences to run before stopping. Default 100000.
    pub fn budget(mut self, budget: usize) -> Self {
        self.bounds.budget = budget;
        self
    }

    /// Longer sequences to run after every short one, each a walk of commands,
    /// answers and orders picked at random. Default: 200 of 12 commands. `walks(0, _)` runs none.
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

    /// Verify on this thread: the report, or how the model is not verified.
    ///
    /// # Errors
    /// The rule a sequence breaks, or what of the check was not done.
    pub fn run(self) -> Result<Report, NotVerified> {
        block_on(self.run_async())
    }

    /// Verify on this thread, and panic with the report if the model is not verified.
    ///
    /// # Panics
    /// When the model is not verified.
    #[track_caller]
    pub fn check(self) {
        if let Err(not) = self.run() {
            panic!("\n{not}\n");
        }
    }
}

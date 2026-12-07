//! Given / when / then specifications of a model, run against the real model
//! in memory.
//!
//! Policies, sagas and views run for real. Calls to stubbed external
//! operations wait until the story answers them, calls to the others run
//! through their adapters while the story records them, and a clock the story
//! controls stamps commands and fires scheduled ones. A story fails on any
//! committed event, rejection, external call or saga defect it does not
//! account for, in any order its concurrent policies and saga steps can run.
//!
//! [`#[story]`](macro@story) lets a story write its values' literals bare
//! (`amount: 100` for an `Int`), as the types their places declare.

/// `#[story]`: inside the item it is on, a literal written where its place
/// declares its type is written as that type, so a story writes
/// `DepositMoney { account_id: "a-1", amount: 100 }` where a `Str` and an
/// `Int` are expected. Feature `derive` (on by default).
///
/// A place declares its type in a struct literal's field (a struct's or an
/// enum variant's) and in an argument of a tuple struct's or a tuple
/// variant's constructor (`Some("sam")`, `CurrentActor::Customer("sam")`);
/// and inside one, in each element of an array, a tuple, a `vec![..]`, a
/// parenthesised value or a reference. An unsuffixed integer, float or
/// string literal there, with its minus, becomes that type through
/// [`IntLiteral`], [`FloatLiteral`] or [`StrLiteral`], and an error about
/// it points at the literal. Everything else is left as written: function and
/// method arguments (`Account::at("a-1")`), suffixed literals (`5_u8`),
/// patterns, const contexts, and macros other than `std`'s `vec!` and
/// `assert!` families, whose arguments are code like any other.
///
/// It only rewrites: a test is `#[test] #[story]`. It goes on a fn, an impl
/// or an inline module, and in a doc test on its `main`:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// #[story]
/// fn main() {
///     Story::new(bank())
///         .scenario()
///         .when(DepositMoney { account_id: "a-1", amount: 100 })
///         .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///         .replied(Balance { balance: 100 })
///         .check();
/// }
/// ```
///
/// A literal in a pattern stays the literal it is, which an `Int` does not
/// match: compare instead (`deposit.amount == 100`).
///
/// ```compile_fail,E0308
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: 100 };
///     if let DepositMoney { amount: 100, .. } = deposit {}
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::story;

use crate::dynamic::OperationKey;
use crate::message::Exit;
use crate::model::Model;
use crate::runtime::{Moment, Wiring};
use crate::saga::{Operation, exit_adapter, result_adapter};
use crate::telemetry::{Meter, SpanContext, Tracer};
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

// The dynamic layer's face of stories: `crate::dynamic` exports these.
pub(crate) mod dialect;
pub(crate) mod dyn_scenario;
mod dyn_story;
pub(crate) mod report;
pub(crate) mod step;

mod expected;
mod explore;
mod literal;
mod replies;
mod run;
mod scenario;
mod script;

pub use expected::{Expected, any_order, in_order};
pub use literal::{FloatLiteral, IntLiteral, StrLiteral};
pub use report::{StepKind, StepReport, StepStatus, StoryFailure};
pub use scenario::{After, Asked, Scenario};
pub use script::ScriptStep;
pub use step::{Quietly, Sent};

// What the runner's parts share, each from the part that defines it.
// A spec (`crate::spec`) reads and fails its steps as a story does, with
// the parts marked `pub(crate)`.
pub(crate) use dialect::{Dialect, RustDialect};
use dialect::{Ended, Term};
use dyn_scenario::{DynScenario, RewriteStep};
pub(crate) use dyn_scenario::{answered, checked, rows_of};
use expected::ExpectedEvents;
use explore::{explore, settle};
pub(crate) use replies::{QueryAnswer, Replies};
pub(crate) use report::{Fail, StepFailed, failing, step_reports};
use report::{Halt, report, story_reports};
use run::run_steps;
pub(crate) use scenario::{holds, matching};
pub(crate) use script::scenario_lines;
pub(crate) use step::{Check, QueryExpect, Shown, summarize};
use step::{
    CheckEmitted, CheckEntries, CheckResources, Checking, Ending, Expectation, Op, Provider,
    Revising, SagaCheck, StartSaga, Step, StreamId, named, one_line, shown, shown_events,
    summarize_all,
};
pub(crate) use step::{Outcome, Sending};

/// The time a story starts at: 2026-01-01T00:00:00Z.
pub(crate) const START: Moment = Moment::from_millis(1_767_225_600_000);

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

#[derive(Clone)]
pub(crate) struct Config {
    pub model: Model,
    pub wiring: Rc<Wiring>,
    pub dialect: Rc<dyn Dialect>,
}

/// A story runner for a model: which external operations the stories answer
/// themselves, and the adapters of the ones that run for real.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// let story = Story::new(bank()).stub::<Score>();
/// let account = Account::at("a-1");
///
/// story
///     .scenario()
///     .given(&account, [AccountEvent::MoneyDeposited {
///         amount: 100.into(),
///         balance_after: 100.into(),
///     }])
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 30.into() })
///     .then(&account, [AccountEvent::MoneyWithdrawn {
///         amount: 30.into(),
///         balance_after: 70.into(),
///     }])
///     .replied(Balance { balance: 70.into() })
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 100.into() })
///     .rejected(WithdrawRejection::InsufficientFunds {
///         balance: 70.into(),
///         requested: 100.into(),
///     })
///     .check();
/// ```
#[derive(Clone)]
pub struct Story {
    pub(crate) config: Rc<Config>,
}

impl std::fmt::Debug for Story {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Story").finish_non_exhaustive()
    }
}

impl Story {
    #[must_use]
    pub fn new(model: Model) -> Story {
        Story {
            config: Rc::new(Config { model, wiring: Rc::default(), dialect: Rc::new(RustDialect) }),
        }
    }

    /// This story, set up further as `set` says.
    pub(crate) fn wired(mut self, set: impl FnOnce(&mut Wiring)) -> Story {
        set(Rc::make_mut(&mut Rc::make_mut(&mut self.config).wiring));
        self
    }

    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub<O: Operation>(self) -> Story {
        self.wired(|wiring| wiring.stub(OperationKey::of::<O>()))
    }

    /// Run an external operation for real, through this adapter. The story
    /// records each call, and asserts it with `call`, then `returned` or `failed`.
    #[must_use]
    pub fn adapter<O, F, Fut>(self, adapter: F) -> Story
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
    pub fn adapter_exit<O, F, Fut>(self, adapter: F) -> Story
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
    {
        self.wired(|wiring| wiring.adapt(OperationKey::of::<O>(), exit_adapter(adapter)))
    }

    /// Record each run's spans with this tracer: see [`telemetry`](crate::telemetry).
    /// A story records none unless it is given one.
    #[must_use]
    pub fn tracer(self, tracer: impl Tracer + 'static) -> Story {
        self.wired(|wiring| wiring.tracer(tracer))
    }

    /// Record each run's metrics with this meter: see [`telemetry`](crate::telemetry).
    /// A story records none unless it is given one.
    #[must_use]
    pub fn meter(self, meter: impl Meter + 'static) -> Story {
        self.wired(|wiring| wiring.meter(meter))
    }

    /// Run in this span, which the tracer recorded (upstream's story run
    /// inside the test's span): each span a step starts (a command's send, a
    /// query, a saga run's link to its starter, a rewrite, a compaction)
    /// continues it, rather than starting a trace of its own. Without a
    /// tracer it changes nothing.
    #[must_use]
    pub fn continuing(self, span: SpanContext) -> Story {
        self.wired(|wiring| wiring.continuing(span))
    }

    /// Record each run's spans and metrics with one recorder, a
    /// [`Recorder`](crate::telemetry::Recorder) say: its tracer and its meter at once.
    #[must_use]
    pub fn telemetry<T: Tracer + Meter + Clone + 'static>(self, telemetry: T) -> Story {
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
    pub fn enforce_invariants(self) -> Story {
        self.wired(Wiring::enforce_invariants)
    }

    /// Start a story: add its steps, then `check` it.
    pub fn scenario(&self) -> Scenario {
        Scenario { config: self.config.clone(), steps: DynScenario::new(), last: PhantomData }
    }
}

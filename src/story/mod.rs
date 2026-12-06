//! Given / when / then specifications of a model, run against the real model
//! in memory.
//!
//! Policies, sagas and views run for real. Calls to stubbed external
//! operations wait until the story answers them, calls to the others run
//! through their adapters while the story records them, and a clock the story
//! controls stamps commands and fires scheduled ones. A story fails on any
//! committed event, rejection, external call or saga defect it does not
//! account for, in any order its concurrent policies and saga steps can run.

use crate::dynamic::OperationKey;
use crate::message::Exit;
use crate::model::Model;
use crate::runtime::{Adapter, Rules, Wiring};
use crate::saga::{Operation, adapter_of};
use crate::telemetry::{Instruments, Meter, SpanContext, Tracer};
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

// The dynamic layer's face of stories: `crate::dynamic` exports these.
pub(crate) mod dialect;
pub(crate) mod dyn_scenario;
pub(crate) mod dyn_story;
pub(crate) mod report;
pub(crate) mod step;

mod expected;
mod explore;
mod replies;
mod run;
mod scenario;
#[cfg(test)]
mod tests;

pub use expected::{Expected, any_order, in_order};
pub use report::{StepReport, StepStatus, StoryFailure};
pub use scenario::{After, Asked, Scenario};
pub use step::{Quietly, Sent};

// What the runner's parts share, each from the part that defines it.
// A spec (`crate::spec`) reads and fails its steps as a story does, with
// the parts marked `pub(crate)`.
pub(crate) use dialect::{Dialect, RustDialect};
use dialect::{Ended, Term};
pub(crate) use dyn_scenario::saga_status_val;
use dyn_scenario::{DynScenario, RewriteStep};
pub(crate) use dyn_scenario::{answered, checked, rows_of};
use expected::ExpectedEvents;
use explore::{explore, settle};
pub(crate) use replies::{QueryAnswer, Replies};
use report::{Failure, Halt, report};
pub(crate) use report::{StepFailed, step_reports};
use run::run_steps;
pub(crate) use scenario::{holds, matching};
pub(crate) use step::{Check, QueryExpect, Shown, summarize};
use step::{
    CheckEmitted, CheckEntries, CheckResources, Checking, Ending, Named, Op, Provider, Revising,
    SagaCheck, StartSaga, Step, StreamId, named, shown, shown_events, summarize_all,
};
pub(crate) use step::{Outcome, Sending};

/// The time a story starts at.
pub(crate) const START: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

#[derive(Clone)]
pub(crate) struct Config {
    pub model: Model,
    pub wiring: Wiring,
    pub dialect: Rc<dyn Dialect>,
    /// What each run records its telemetry with: nothing, by default.
    pub instruments: Instruments,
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

impl Story {
    #[must_use]
    pub fn new(model: Model) -> Story {
        Story {
            config: Rc::new(Config {
                model,
                wiring: Wiring::default(),
                dialect: Rc::new(RustDialect),
                instruments: Instruments::default(),
            }),
        }
    }

    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub<O: Operation>(mut self) -> Story {
        Rc::make_mut(&mut self.config)
            .wiring
            .stubbed
            .insert(OperationKey::of::<O>());
        self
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
        let adapter = Rc::new(adapter);
        self.adapter_exit::<O, _, _>(move |operation| {
            let call = adapter(operation);
            async move { Exit::from(call.await) }
        })
    }

    /// Like [`adapter`](Self::adapter), for an adapter that can also die
    /// (`Exit::Die`), as a call whose transport breaks does: the policy or
    /// saga run that made the call dies with the defect. Assert it with `died`.
    #[must_use]
    pub fn adapter_exit<O, F, Fut>(mut self, adapter: F) -> Story
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Exit<O::Output, O::Error>> + 'static,
    {
        Rc::make_mut(&mut self.config).wiring.adapters.insert(
            OperationKey::of::<O>(),
            Adapter {
                call: adapter_of(adapter),
                observes_calls: false,
            },
        );
        self
    }

    /// Record each run's spans with this tracer: see [`telemetry`](crate::telemetry).
    /// A story records none unless it is given one.
    #[must_use]
    pub fn tracer(mut self, tracer: impl Tracer + 'static) -> Story {
        Rc::make_mut(&mut self.config).instruments.tracer = Some(Rc::new(tracer));
        self
    }

    /// Record each run's metrics with this meter: see [`telemetry`](crate::telemetry).
    /// A story records none unless it is given one.
    #[must_use]
    pub fn meter(mut self, meter: impl Meter + 'static) -> Story {
        Rc::make_mut(&mut self.config).instruments.meter = Some(Rc::new(meter));
        self
    }

    /// Run in this span, which the tracer recorded (upstream's story run
    /// inside the test's span): each span a step starts (a command's send, a
    /// query, a saga run's link to its starter, a rewrite, a compaction)
    /// continues it, rather than starting a trace of its own. Without a
    /// tracer it changes nothing.
    #[must_use]
    pub fn continuing(mut self, span: SpanContext) -> Story {
        Rc::make_mut(&mut self.config).instruments.continuing = Some(span);
        self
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
    pub fn enforce_invariants(mut self) -> Story {
        Rc::make_mut(&mut self.config).wiring.rules = Rules::Enforced;
        self
    }

    /// Start a story: add its steps, then `check` it.
    pub fn scenario(&self) -> Scenario {
        Scenario {
            config: self.config.clone(),
            steps: DynScenario::new(),
            last: PhantomData,
        }
    }
}

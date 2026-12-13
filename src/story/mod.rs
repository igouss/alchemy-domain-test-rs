//! Given / when / then specifications: a [`Story`](crate::Story) says what a system does,
//! in upstream's vocabulary, and runs on a [`Driver`](crate::driver::Driver) of it.
//!
//! A story of what a client does and sees ([`BlackBox`]) runs on any
//! driver: the model in memory ([`InMemory`](crate::InMemory)), and an
//! application behind its own ports ([`App`](crate::driver::App)), so one
//! story holds of both. A story that also looks inside the model
//! ([`WhiteBox`]) runs only in memory, and says so at compile time.
//!
//! In memory, policies, sagas and views run for real, and the story fails
//! on anything it does not account for, in any order its concurrent policies
//! and saga steps can run: see [`InMemory`](crate::InMemory).
//!
//! [`#[story]`](macro@crate::story) lets a story write its values' literals bare
//! (`amount: 100` for an `Int`), as the types their places declare.
//!
//! # Examples
//!
//! A story run for its outcome rather than checked, and the step its
//! failure names; two deposits whose events may commit in either order:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::*;
//! use alchemy_domain_test::story::{Expected, StepKind, StepReport, StepStatus, StoryFailure, any_order};
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let a1 = Account::at("a-1");
//!     let deposits: Expected<AccountEvent> = any_order([
//!         AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
//!         AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
//!     ]);
//!     let story = Story::new()
//!         .given(&a1, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
//!         .provide(CurrentActor::Customer("sam"))
//!         .when(DepositMoney { account_id: "a-1", amount: 100 })
//!         .when(DepositMoney { account_id: "a-1", amount: 50 })
//!         .then(&a1, [deposits])
//!         .replied(Balance { balance: 100 });
//!     let failure: StoryFailure = story.outcome_on(&InMemory::new(bank()?)).unwrap_err();
//!     let failed: &StepReport = &failure.steps()[failure.step() - 1];
//!     assert_eq!((failed.kind, failed.status), (StepKind::Replied, StepStatus::Failed));
//!     Ok(())
//! }
//! ```

use crate::Model;
use crate::dynamic::Halt;
use crate::runtime::{Moment, Wiring};
use std::rc::Rc;

// The erased layer's face of stories, which the binding drives.
#[cfg(feature = "wasm")]
mod binding;
pub(crate) mod dialect;
pub(crate) mod dyn_story;
pub(crate) mod report;
pub(crate) mod step;

mod expected;
mod explore;
pub(crate) mod literal;
mod probe;
mod render;
mod replies;
mod run;
mod script;
mod session;
pub(crate) mod spec;
mod typed;

pub(crate) use expected::IntoExpected;
pub use expected::{Expected, any_order, in_order};
pub use literal::Literal;
pub use probe::{AsProvided, Probe, Unanswered, Violation};
pub use report::{StepKind, StepReport, StepStatus, StoryFailure};
pub use script::{Expects, Probing, ScriptStep};
pub use step::{Quietly, Sent};
pub(crate) use typed::Carrying;
pub use typed::{After, Asked, Peeked, Read};

pub(crate) use dialect::{Dialect, RustDialect};
use dialect::{Ended, Term};
pub(crate) use dyn_story::DynStory;
use dyn_story::RewriteStep;
pub(crate) use dyn_story::{answered, rows_of};
use expected::ExpectedEvents;
use explore::{explore, hand_over, settle};
pub(crate) use probe::{InSession, ProbeCheck, as_provided, probe_check};
use probe::{Session, check_holds};
use replies::{QueryAnswer, ReadAnswer, Replies};
use report::{Fail, FailedAt, StepFailed, failing, step_reports};
use report::{report, story_reports};
use run::{Held, run_steps};
pub(crate) use script::{story_lines, together};
pub(crate) use session::run_session;
pub(crate) use step::Outcome;
use step::{
    Among, Carried, Carries, CheckEmitted, CheckEntries, CheckResources, Checking, CommitGiven,
    Computes, Ending, NotProvided, Op, Pattern, Provider, Revise, Revising, SagaCheck, Shown,
    StreamId, Unrevised, Unshared, Unstreamed, named, one_line, shown, shown_events, summarize,
    summarize_all, with_carried,
};
pub(crate) use step::{
    Check, ClientRead, Expecting, QueryExpect, QueryStep, ReadExpect, ReadStep, Sending, Step,
};

/// The time a story starts at: 2026-01-01T00:00:00Z.
pub(crate) const START: Moment = Moment::from_millis(1_767_225_600_000);

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

/// The reach of a story of what a client of the system does and sees: it
/// runs on any [`Driver`](crate::driver::Driver). See [`Story`'s
/// example](crate::Story#examples).
#[derive(Debug)]
pub struct BlackBox;

/// The reach of a story that also looks inside the model (history it
/// places, events, states, views, calls, sagas): it runs only on the model
/// in memory, [`InMemory`](crate::InMemory), and does not compile on an
/// application's driver:
///
/// ```compile_fail,E0277
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// # use alchemy_domain_test::driver::AppDriver;
/// # use todo_service::{Storage, TodoApp};
/// #[story]
/// fn main() {
///     let account = Account::at("a-1");
///     Story::new()
///         .given(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///         .check_on(&AppDriver::<TodoApp>::new(Storage::Table));
/// }
/// // error[E0277]: `AppDriver<TodoApp>` cannot run a story that looks inside the model
/// ```
///
/// See [the context module's example](crate::context#examples), whose
/// `provide_with` makes one.
#[derive(Debug)]
pub struct WhiteBox;

/// Which reach of story a driver runs, and why no other crate says (the
/// sealed-trait pattern: the trait is public, the module that holds it is not).
pub(crate) mod sealed {
    use super::BlackBox;
    use crate::driver::Driver;

    /// A driver runs a story of this reach: every driver a
    /// [`BlackBox`] one, only the model in memory a
    /// [`WhiteBox`](super::WhiteBox) one.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` cannot run a story that looks inside the model",
        label = "a driver of the system as its clients see it",
        note = "only `InMemory` runs a story with a step that looks inside the model (given, then, state, view, emitted, streamed, resource, a call, a saga, a rewrite, when_as, holds_rule); one of when, replied, rejected, the queries, provide, clock, advance and holds runs on any driver"
    )]
    pub trait Runs<Reach> {}

    impl<D: Driver> Runs<BlackBox> for D {}
}

/// What a run of a story asserts, at its end, of what it set off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Only what a client sees: no committed event, no real external call.
    BlackBox,
    /// Everything, as upstream's story: every committed event and every real external call.
    WhiteBox,
}

#[derive(Clone)]
pub(crate) struct Config {
    pub model: Model,
    pub wiring: Rc<Wiring>,
    pub dialect: Rc<dyn Dialect>,
    pub reach: Reach,
}

impl Config {
    /// What a model verification runs with: the model as the driver keeps
    /// it, with its stubs, adapters and rules.
    pub(crate) fn of(model: &Model, wiring: &Rc<Wiring>) -> Config {
        Config {
            model: model.clone(),
            wiring: wiring.clone(),
            dialect: Rc::new(RustDialect),
            reach: Reach::WhiteBox,
        }
    }
}

/// Run a story on a model in memory, once per order of its concurrent
/// work that can matter.
pub(crate) async fn run_in_memory(
    model: &Model,
    wiring: &Rc<Wiring>,
    story: &DynStory,
) -> Result<(), Halt> {
    let mut config = Config {
        dialect: story.dialect.clone(),
        reach: story.reach(),
        ..Config::of(model, wiring)
    };
    if Held::any(&story.steps) {
        let mut holding = Wiring::clone(wiring);
        holding.rules.held = true;
        config.wiring = Rc::new(holding);
    }
    explore(&config, &story.steps).await
}

//! Given / when / then specifications: a [`Story`] says what a system does,
//! in upstream's vocabulary, and runs on a [`Driver`] of it.
//!
//! A story of what a client does and sees ([`BlackBox`]: `when`,
//! `replied`, `rejected`, the queries, `provide`, `clock`, `advance`,
//! `holds`) runs on any driver: the model in memory
//! ([`InMemory`](crate::driver::InMemory)), and an application behind its
//! own ports ([`App`](crate::driver::App)), so one story holds of both. A
//! story that also looks inside the model ([`WhiteBox`]: `given` history,
//! `then` events, states, views, calls and sagas) runs only in memory, and
//! says so at compile time.
//!
//! In memory, policies, sagas and views run for real, and the story fails
//! on anything it does not account for, in any order its concurrent policies
//! and saga steps can run: see [`InMemory`](crate::driver::InMemory).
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
/// # use alchemy_domain_test::model::DefinitionError;
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///      Story::new()
///          .given(&Account::at("a-1"), [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
///          .provide(CurrentActor::Customer("sam"))
///          .when(DepositMoney { account_id: "a-1", amount: 100 })
///          .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///          .replied(Balance { balance: 100 })
///          .check_on(&InMemory::new(bank()?));
///     Ok(())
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
///      let deposit = DepositMoney { account_id: "a-1", amount: 100 };
///      if let DepositMoney { amount: 100, .. } = deposit {}
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::story;

use crate::driver::Driver;
use crate::dynamic::Halt;
use crate::model::Model;
use crate::runtime::{Moment, Wiring, block_on};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

// The dynamic layer's face of stories: `crate::dynamic` exports these.
pub(crate) mod dialect;
pub(crate) mod dyn_story;
pub(crate) mod report;
pub(crate) mod step;

mod expected;
mod explore;
mod literal;
mod probe;
mod render;
mod replies;
mod run;
mod script;
mod session;
mod typed;

pub use expected::{Expected, IntoExpected, any_order, in_order};
pub use literal::{ArrayLiteral, FloatLiteral, IntLiteral, StrLiteral};
pub use probe::{AsProvided, Probe, Unanswered, Violation};
pub use report::{StepKind, StepReport, StepStatus, StoryFailure};
pub use script::{Expects, ScriptStep};
pub use step::{Quietly, Sent};
pub(crate) use typed::Carrying;
pub use typed::{After, Asked, Peeked, Read};

pub(crate) use dialect::{Dialect, RustDialect};
use dialect::{Ended, Term};
pub(crate) use dyn_story::DynStory;
use dyn_story::RewriteStep;
pub(crate) use dyn_story::{answered, checked, rows_of};
use expected::ExpectedEvents;
use explore::{explore, settle};
pub(crate) use probe::{InSession, ProbeCheck, as_provided, probe_check};
use probe::{Session, check_holds};
use replies::{QueryAnswer, ReadAnswer, Replies};
use report::{Fail, StepFailed, failing, step_reports};
use report::{report, story_reports};
use run::run_steps;
pub(crate) use script::{story_lines, together};
pub(crate) use session::run_session;
pub(crate) use step::Outcome;
use step::{
    Carried, CheckEmitted, CheckEntries, CheckResources, Checking, Computes, Ending, Expectation,
    Op, Provider, Revising, SagaCheck, Shown, StreamId, named, one_line, shown, shown_events,
    summarize, summarize_all, with_carried,
};
pub(crate) use step::{
    Check, ClientRead, Expecting, QueryExpect, QueryStep, ReadExpect, ReadStep, Sending, Step,
};

/// The time a story starts at: 2026-01-01T00:00:00Z.
pub(crate) const START: Moment = Moment::from_millis(1_767_225_600_000);

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

/// The reach of a story of what a client of the system does and sees: it
/// runs on any [`Driver`].
#[derive(Debug)]
pub struct BlackBox;

/// The reach of a story that also looks inside the model (history it
/// places, events, states, views, calls, sagas): it runs only on the model
/// in memory, [`InMemory`](crate::driver::InMemory).
#[derive(Debug)]
pub struct WhiteBox;

/// A driver runs a story of this reach: every driver a [`BlackBox`] one,
/// only the model in memory a [`WhiteBox`] one. A story that looks inside
/// the model does not compile on an application's driver:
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
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot run a story that looks inside the model",
    label = "a driver of the system as its clients see it",
    note = "only `InMemory` runs a story with a step that looks inside the model (given, then, state, view, emitted, streamed, resource, a call, a saga, a rewrite, when_as); one of when, replied, rejected, the queries, provide, clock, advance and holds runs on any driver"
)]
pub trait Runs<Reach> {}

impl<D: Driver> Runs<BlackBox> for D {}

/// What a run of a story asserts, at its end, of what it set off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Only what a client sees: no committed event, no real external call.
    BlackBox,
    /// Everything, as upstream's story: every committed event and every real external call.
    WhiteBox,
}

/// What one run of a story on the model in memory is set up with.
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
    let config = Config {
        dialect: story.dialect.clone(),
        reach: story.reach(),
        ..Config::of(model, wiring)
    };
    explore(&config, &story.steps).await
}

/// A story: its steps, in upstream's vocabulary, run on a driver with
/// [`check_on`](Self::check_on), [`outcome_on`](Self::outcome_on) or
/// [`run_on`](Self::run_on), each run in a fresh session of it. Nothing
/// runs until then, and one story runs on any number of drivers.
///
/// `Reach` is [`BlackBox`] until a step looks inside the model, and
/// [`WhiteBox`] from then on: only [`InMemory`](crate::driver::InMemory)
/// runs a white-box story. `Last` types what the last step lets the next
/// assert: after [`when`](Self::when) a command `C` ([`After<C>`]),
/// `replied` and `rejected` take only what `C` declares; after a
/// `query_rejected` of `Q` ([`Asked<Q>`]), `rejected` takes only what
/// `Q` refuses with. An assertion, or a query that asserts its own answer,
/// leaves `()`; the steps that only look (`then`, `state`, ...) or set
/// the scene (`clock`, `provide`) keep it, so `.when(c).then(..).replied(r)`
/// reads as upstream's. `Carried` is what the last [`provide`](Self::provide)
/// gave the story, `()` before one: a step sends, asks or reads only what
/// declares a request context the story [`Carries`](crate::context::Carries). A `when` no step asserts passes when the command
/// is accepted; one rejected fails the story, unless the next step is its
/// `rejected`.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::BlackBox;
/// # use bank_domain::*;
/// # use alchemy_domain_test::model::DefinitionError;
/// /// What any bank does with a deposit, whatever keeps its accounts.
/// #[story]
/// fn a_deposit_is_added_to_the_balance() -> Story<BlackBox, (), CurrentActor> {
///     Story::new()
///         .provide(CurrentActor::Customer("sam"))
///         .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
///         .when(DepositMoney { account_id: "a-1", amount: 100 })
///         .when(DepositMoney { account_id: "a-1", amount: 50 })
///         .replied(Balance { balance: 150 })
///         .query(AccountTotal, ForAccount { account: "a-1" }, Total { total: 150, movements: 2 })
/// }
///
/// a_deposit_is_added_to_the_balance().check_on(&InMemory::new(bank()?));
/// # Ok::<(), DefinitionError>(())
/// ```
///
/// Its `Display` writes it back as its steps:
///
/// ```text
/// Story::new()
///     .provide(Customer("sam"))
///     .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: <redacted> })
///     .when(DepositMoney { account_id: "a-1", amount: 100 })
///     .when(DepositMoney { account_id: "a-1", amount: 50 })
///     .replied(Balance { balance: 150 })
///     .query(AccountTotal, ForAccount { account: "a-1" }, Total { total: 150, movements: 2 })
/// ```
///
/// each value as its `Debug` form (which a `#[story]` reads as written where
/// its place declares its type), a [`Redacted`](crate::message::Redacted) value never
/// printed, a check the story's code holds as a comment, and a step that
/// looks inside the model as a comment of its line in a report.
#[must_use = "a story does nothing until it is run: end it with .check_on(&driver)"]
pub struct Story<Reach = BlackBox, Last = (), Carried = ()> {
    steps: DynStory,
    /// What it carries, which each step that sends, asks or reads takes what it declares from.
    carried: Carrying<Carried>,
    reach: PhantomData<Typed<Reach, Last>>,
}

/// What a story's type says of it, and nothing it holds.
type Typed<Reach, Last> = fn() -> (Reach, Last);

impl Story {
    /// A story with no steps yet.
    pub fn new() -> Story {
        Story::of(DynStory::black_box())
    }

    /// A story of these steps, each of which names its blocks by their Rust types.
    pub(crate) fn of(steps: DynStory) -> Story {
        Story { steps, carried: Carrying::Value(Rc::new(())), reach: PhantomData }
    }
}

impl Default for Story {
    fn default() -> Story {
        Story::new()
    }
}

impl<R, L, X> Clone for Story<R, L, X> {
    fn clone(&self) -> Self {
        Story { steps: self.steps.clone(), carried: self.carried.clone(), reach: PhantomData }
    }
}

impl<R, L, X> fmt::Debug for Story<R, L, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Story").finish_non_exhaustive()
    }
}

impl<R, L, X> Story<R, L, X> {
    /// The same story with steps added, typed for its reach and for what its
    /// last step is.
    fn then_do<Reach, Last>(self, add: impl FnOnce(DynStory) -> DynStory) -> Story<Reach, Last, X> {
        Story { steps: add(self.steps), carried: self.carried, reach: PhantomData }
    }

    /// The story with a group of steps added: `steps`, a fn over a story,
    /// written once and used by many stories (upstream's
    /// `asSam = Story.provide(CurrentActor, sam)`, spread into their steps).
    /// A group that provides says what the story carries after it; one that
    /// sends what declares a request context says it needs a story that
    /// [`Carries`](crate::context::Carries) it:
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::story::After;
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::model::DefinitionError;
    /// #[story]
    /// fn as_sam<R, L, X>(story: Story<R, L, X>) -> Story<R, L, CurrentActor> {
    ///     story.provide(CurrentActor::Customer("sam"))
    /// }
    ///
    /// #[story]
    /// fn deposits_100<R, L, X: Carries<CurrentActor>>(
    ///     story: Story<R, L, X>,
    /// ) -> Story<R, After<DepositMoney>, X> {
    ///     story.when(DepositMoney { account_id: "a-1", amount: 100 })
    /// }
    ///
    /// #[story]
    /// fn main() -> Result<(), DefinitionError> {
    ///     Story::new()
    ///         .with(as_sam)
    ///         .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
    ///         .with(deposits_100)
    ///         .replied(Balance { balance: 100 })
    ///         .check_on(&InMemory::new(bank()?));
    ///     Ok(())
    /// }
    /// ```
    pub fn with<R2, L2, X2>(
        self,
        steps: impl FnOnce(Story<R, L, X>) -> Story<R2, L2, X2>,
    ) -> Story<R2, L2, X2> {
        steps(self)
    }

    /// Write its reports and its `Display` in another dialect: how values
    /// are shown, and what the steps a report suggests are called.
    pub fn dialect(self, dialect: impl Dialect) -> Story<R, L, X> {
        self.then_do(|steps| steps.dialect(dialect))
    }

    /// Run the story on a driver, in a fresh session of it. Await it on any
    /// executor when the driver or an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story; or
    /// the session that could not start.
    pub async fn run_on<D: Driver + Runs<R>>(&self, driver: &D) -> Result<(), StoryFailure> {
        driver.run_story(&self.steps).await.map_err(Halt::failure)
    }

    /// Run the story on a driver on this thread: how it failed, if it did.
    ///
    /// # Errors
    /// As [`run_on`](Self::run_on).
    pub fn outcome_on<D: Driver + Runs<R>>(&self, driver: &D) -> Result<(), StoryFailure> {
        block_on(self.run_on(driver))
    }

    /// Run the story on a driver on this thread, and panic with the report
    /// if it fails.
    ///
    /// # Panics
    /// When an expectation does not hold.
    #[track_caller]
    pub fn check_on<D: Driver + Runs<R>>(&self, driver: &D) {
        if let Err(failure) = self.outcome_on(driver) {
            panic!("\n{failure}\n");
        }
    }
}

/// Its steps, erased: a story of any type, to keep with others or to run
/// as a dynamic one.
impl<R, L, X> From<Story<R, L, X>> for DynStory {
    fn from(story: Story<R, L, X>) -> DynStory {
        story.steps
    }
}

/// The story, written back as its steps: see [`Story`].
impl<R, L, X> fmt::Display for Story<R, L, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.steps, f)
    }
}

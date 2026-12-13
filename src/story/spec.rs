//! A story: a specification's steps, run on a driver.

use super::sealed::Runs;
use super::{BlackBox, Carrying, DynStory, StoryFailure};
use crate::driver::Driver;
use crate::dynamic::Halt;
use crate::runtime::block_on;
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

/// A story: its steps, in upstream's vocabulary, run on a driver, each run
/// in a fresh session of it. Nothing runs until then, and one story runs on
/// any number of drivers.
///
/// `Reach` is [`BlackBox`] until a step looks inside the model, and
/// [`WhiteBox`](super::WhiteBox) from then on: only [`InMemory`](crate::InMemory)
/// runs a white-box story. `Last` types what the last step lets the next
/// assert: after [`when`](Self::when) a command `C` ([`After<C>`](super::After)),
/// `replied` and `rejected` take only what `C` declares; after a
/// `query_rejected` of `Q` ([`Asked<Q>`](super::Asked)), `rejected` takes only what
/// `Q` refuses with. An assertion, or a query that asserts its own answer,
/// leaves `()`; the steps that only look (`then`, `state`, ...) or set
/// the scene (`clock`, `provide`) keep it, so `.when(c).then(..).replied(r)`
/// reads as upstream's. `Carried` is what the last [`provide`](Self::provide)
/// gave the story, `()` before one: a step sends, asks or reads only what
/// declares a request context the story [`Carries`](crate::context::Carries). A `when` no step asserts passes when the command
/// is accepted; one rejected fails the story, unless the next step is its
/// `rejected`.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::{After, BlackBox};
/// # use bank_domain::*;
/// # use alchemy_domain_test::DefinitionError;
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
/// /// Sam deposits into a new account: its caller asserts what a deposit answers.
/// #[story]
/// fn sam_deposits(amount: Cents) -> Story<BlackBox, After<DepositMoney>, CurrentActor> {
///     Story::new()
///         .provide(CurrentActor::Customer("sam"))
///         .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
///         .when(DepositMoney { account_id: "a-1", amount })
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let bank = InMemory::new(bank()?);
///     a_deposit_is_added_to_the_balance().check_on(&bank);
///     sam_deposits(Cents::new(100)).replied(Balance { balance: 100 }).check_on(&bank);
///     let too_large = sam_deposits(Cents::new(20_000));
///     too_large.rejected(DepositRejection::TooLarge { max: 10_000 }).check_on(&bank);
///     Ok(())
/// }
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
/// each value as the code that builds it ([`Message::fmt_code`](crate::Message::fmt_code),
/// which a `#[story]` reads as written where its place declares its type), a
/// [`Redacted`](crate::Redacted) value never
/// printed, a check the story's code holds as a comment, and a step that
/// looks inside the model as a comment of its line in a report.
#[must_use = "a story does nothing until it is run: end it with .check_on(&driver)"]
pub struct Story<Reach = BlackBox, Last = (), Carried = ()> {
    pub(super) steps: DynStory,
    /// What it carries, which each step that sends, asks or reads takes what it declares from.
    pub(super) carried: Carrying<Carried>,
    pub(super) reach: PhantomData<Typed<Reach, Last>>,
}

/// What a story's type says of it, and nothing it holds.
type Typed<Reach, Last> = fn() -> (Reach, Last);

impl Story {
    /// A story with no steps yet.
    pub fn new() -> Story {
        Story {
            steps: DynStory::black_box(),
            carried: Carrying::Value(Rc::new(())),
            reach: PhantomData,
        }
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
    pub(super) fn then_do<Reach, Last>(
        self,
        add: impl FnOnce(DynStory) -> DynStory,
    ) -> Story<Reach, Last, X> {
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
    /// # use alchemy_domain_test::context::Carries;
    /// # use alchemy_domain_test::story::After;
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::DefinitionError;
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

    /// Run the story on a driver, in a fresh session of it. Await it on any
    /// executor when the driver or an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story; or
    /// the session that could not start.
    pub async fn run_on<D: Driver + Runs<R>>(&self, driver: &D) -> Result<(), StoryFailure> {
        driver.run_story(&self.steps).await.map_err(Halt::failure)
    }

    /// Run the story on a driver on this thread.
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
        f.write_str(&self.steps.written())
    }
}

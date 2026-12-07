//! Implementation-agnostic given / when / then specifications: a [`Spec`]
//! says what a system does as its clients see it, and runs against any
//! [`Driver`] of it, an event-sourced model or not.
//!
//! A spec records only what a client does and observes: it sets the
//! system up with commands (`setup`), provides services (who is calling),
//! sets the clock, sends a command (`when`) and asserts its reply or its
//! rejection, and asks queries. It knows nothing of how the system keeps
//! its state (no events, no aggregate state, no views): the same spec
//! holds of a CRUD service over SQL, an HTTP API, a hexagonal app's ports,
//! and an event-sourced model run by a [`HostDriver`](crate::driver::HostDriver).
//!
//! A `holds` step names a check of what the system holds, an `async`
//! closure that asks its queries through a [`Probe`]: the check a driver
//! verification's invariant is ([`Verify::driver`](crate::verify::Verify::driver)).
//!
//! A spec is a value: write it once, in a function, and run it against
//! every driver of the system. A failure reads as a story's
//! ([`StoryFailure`]): the reason, then each step (✓ passed, ✗ failed,
//! blank: not run), with no events section, as a black box has none.
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::host::Host;
//! # use bank_domain::*;
//! /// What any bank does with a deposit, whatever keeps its accounts.
//! fn a_deposit_is_added_to_the_balance() -> Spec {
//!     Spec::new()
//!         .setup(DepositMoney { account_id: "a-1".into(), amount: 100.into() })
//!         .when(DepositMoney { account_id: "a-1".into(), amount: 50.into() })
//!         .replied(Balance { balance: 150.into() })
//!         .query::<AccountTotal>(
//!             ForAccount { account: "a-1".into() },
//!             Total { total: 150.into(), movements: 2 },
//!         )
//! }
//!
//! // The event-sourced bank, a fresh host each run.
//! let model = HostDriver::with(|| {
//!     Host::builder(bank()).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
//! });
//! a_deposit_is_added_to_the_balance().check_on(&model);
//! ```
//!
//! [`DynSpec`] is the erased step list a spec
//! lowers into. Either writes itself back as its steps (`Display`):
//!
//! ```text
//! Spec::new()
//!     .setup(DepositMoney { account_id: "a-1", amount: 100 })
//!     .when(DepositMoney { account_id: "a-1", amount: 50 })
//!     .replied(Balance { balance: 150 })
//!     .query::<AccountTotal>(ForAccount { account: "a-1" }, Total { total: 150, movements: 2 })
//! ```
//!
//! each value as the dialect shows it (its `Debug` form in Rust, which may
//! need writing as Rust: `.into()` on a string, say), a
//! [`Redacted`](crate::message::Redacted) value never printed, and a check
//! the spec's code holds written as a comment.

mod commands;
mod dyn_reads;
pub(crate) mod dyn_spec;
mod holds;
pub(crate) mod probe;
mod reads;
pub(crate) mod render;
mod run;
pub(crate) mod step;

pub use probe::{Probe, Unanswered, Violation};

use crate::driver::Driver;
use crate::runtime::block_on;
use crate::story::StoryFailure;
use std::fmt;
use std::marker::PhantomData;

use dyn_spec::DynSpec;

/// A spec's steps: see [the module](self). Nothing runs until
/// [`check_on`](Self::check_on), [`outcome_on`](Self::outcome_on) or
/// [`run_on`](Self::run_on), each against a driver, in a fresh session of
/// it: the same spec runs against any number of drivers.
///
/// `Last` types what the last step lets the next assert: after
/// [`when`](Self::when) a command `C` ([`After<C>`](crate::story::After)),
/// `replied` and `rejected` take only what `C` declares; after a
/// `query_rejected` of `Q` ([`Asked<Q>`](crate::story::Asked)),
/// `rejected` takes only what `Q` refuses with. Every other step, and
/// those assertions, leave a plain `Spec`: a spec function returns one.
/// A `when` no step asserts passes when the command is accepted; one
/// rejected fails the spec, unless the next step is its `rejected`.
#[must_use = "a spec does nothing until it is run: end it with .check_on(&driver)"]
#[derive(Debug)]
pub struct Spec<Last = ()> {
    steps: DynSpec,
    last: PhantomData<Last>,
}

impl Spec {
    /// A spec with no steps yet.
    pub fn new() -> Spec {
        Spec {
            steps: DynSpec::new(),
            last: PhantomData,
        }
    }
}

impl Spec {
    /// A spec of these steps, each of which names its blocks by their Rust types.
    pub(crate) fn of(steps: DynSpec) -> Spec {
        Spec {
            steps,
            last: PhantomData,
        }
    }
}

impl Default for Spec {
    fn default() -> Spec {
        Spec::new()
    }
}

impl<Last> Clone for Spec<Last> {
    fn clone(&self) -> Self {
        Spec {
            steps: self.steps.clone(),
            last: PhantomData,
        }
    }
}

impl<Last> Spec<Last> {
    /// The same spec with a step added, typed for what it lets the next step assert.
    fn then_do<Next>(self, add: impl FnOnce(DynSpec) -> DynSpec) -> Spec<Next> {
        Spec {
            steps: add(self.steps),
            last: PhantomData,
        }
    }

    /// Run the spec against a driver, in a fresh session of it. Await it on
    /// any executor when the driver does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole spec; or
    /// the session that could not start.
    pub async fn run_on<D: Driver>(&self, driver: &D) -> Result<(), StoryFailure> {
        self.steps.run_on(driver).await
    }

    /// Run the spec against a driver on this thread: how it failed, if it did.
    ///
    /// # Errors
    /// As [`run_on`](Self::run_on).
    pub fn outcome_on<D: Driver>(&self, driver: &D) -> Result<(), StoryFailure> {
        block_on(self.run_on(driver))
    }

    /// Run the spec against a driver on this thread, and panic with the
    /// report if it fails.
    ///
    /// # Panics
    /// When an expectation does not hold.
    #[track_caller]
    pub fn check_on<D: Driver>(&self, driver: &D) {
        if let Err(failure) = self.outcome_on(driver) {
            panic!("\n{failure}\n");
        }
    }
}

/// Its steps, erased: a spec of any type, to keep with others or to run
/// as a dynamic one.
impl<Last> From<Spec<Last>> for DynSpec {
    fn from(spec: Spec<Last>) -> DynSpec {
        spec.steps
    }
}

/// The spec, written back as its steps: see [the module](self).
impl<Last> fmt::Display for Spec<Last> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.steps, f)
    }
}

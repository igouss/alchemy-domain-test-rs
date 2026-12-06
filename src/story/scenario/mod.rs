//! A typed story's steps: a [`Scenario`] lowers each into its
//! [`DynScenario`]'s, in a file per family of steps.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use crate::runtime::block_on;
use std::marker::PhantomData;
use std::rc::Rc;

use super::{Config, DynScenario, Halt, StoryFailure, explore};

pub use commands::After;
pub use reads::Asked;
pub(crate) use reads::{holds, matching};

/// The steps of a story. Nothing runs until `check`, `outcome` or `run`.
///
/// Each step lowers into a [`DynScenario`]'s:
/// a typed story is a dynamic story whose values are known to be of the
/// model's types.
#[must_use = "a scenario does nothing until it is run: end it with .check()"]
pub struct Scenario<Last = ()> {
    pub(super) config: Rc<Config>,
    pub(super) steps: DynScenario,
    pub(super) last: PhantomData<Last>,
}

impl std::fmt::Debug for Scenario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scenario").finish_non_exhaustive()
    }
}

impl<Last> Scenario<Last> {
    /// The same story with steps added, typed for what its last step is.
    fn then_do<Next>(self, add: impl FnOnce(DynScenario) -> DynScenario) -> Scenario<Next> {
        Scenario {
            config: self.config,
            steps: add(self.steps),
            last: PhantomData,
        }
    }

    /// Run the story, once per order of its concurrent work that can matter.
    /// Await it on any executor when an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story.
    pub async fn run(self) -> Result<(), StoryFailure> {
        explore(&self.config, &self.steps.steps)
            .await
            .map_err(Halt::failure)
    }

    /// Run the story on this thread: how it failed, if it did.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story.
    pub fn outcome(self) -> Result<(), StoryFailure> {
        block_on(self.run())
    }

    /// Run the story on this thread, and panic with the report if it fails.
    ///
    /// # Panics
    /// When an expectation does not hold.
    #[track_caller]
    pub fn check(self) {
        if let Err(failure) = self.outcome() {
            panic!("\n{failure}\n");
        }
    }
}

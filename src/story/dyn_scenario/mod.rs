//! The steps of a story, over erased values: a story written at run time
//! (by a binding to another language) builds them directly, and a typed
//! [`Scenario`](super::Scenario) lowers each of its steps into one.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use crate::runtime::block_on;
use std::future::Future;

use super::{Halt, Step, Story, explore};

pub(crate) use reads::{answered, checked, rows_of};
pub(super) use revisions::RewriteStep;

/// The steps of a story, each naming the model's blocks by name and its
/// values as [`Val`](crate::dynamic::Val)s: the story a model defined at run time is specified by.
/// Nothing runs until [`run`](Self::run) or [`outcome`](Self::outcome).
///
/// It names an aggregate instance by its stream ([`StreamRef::aggregate`](crate::dynamic::StreamRef::aggregate)),
/// a view, a stream, a query or a saga by its name, an operation by its
/// [`OperationRef`](crate::dynamic::OperationRef) and a service by its name. A name finds only a block
/// declared without a Rust type (in a [`ModelSpec`](crate::dynamic::ModelSpec)):
/// a typed block is a typed [`Scenario`](super::Scenario)'s to name.
///
/// A command is found by its tag ([`Message::tag`](crate::message::Message::tag)), as
/// upstream names a command by its `_tag`: `when` sends it to the
/// aggregate or the decision that lists a command of that name.
///
/// `rejected` and `replied` are checked against what the last `when` (or
/// `query`) answered, whatever it was: a dynamic story has no types to check
/// them against before it runs.
#[must_use = "a scenario does nothing until it is run: end it with .run(&story) or .outcome(&story)"]
#[derive(Clone, Default)]
pub struct DynScenario {
    pub(super) steps: Vec<Step>,
}

impl std::fmt::Debug for DynScenario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DynScenario").finish_non_exhaustive()
    }
}

impl DynScenario {
    /// A story with no steps yet.
    pub fn new() -> DynScenario {
        DynScenario::default()
    }

    pub(super) fn step(mut self, step: Step) -> DynScenario {
        self.steps.push(step);
        self
    }

    /// Run the story on a model, once per order of its concurrent work that
    /// can matter. Await it on any executor when an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story, or
    /// the first fault of a host's callback.
    pub fn run(self, story: &Story) -> impl Future<Output = Result<(), Halt>> + 'static {
        let config = story.config.clone();
        async move { explore(&config, &self.steps).await }
    }

    /// [`run`](Self::run) on this thread.
    ///
    /// # Errors
    /// As [`run`](Self::run).
    pub fn outcome(self, story: &Story) -> Result<(), Halt> {
        block_on(self.run(story))
    }
}

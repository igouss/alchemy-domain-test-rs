//! The steps of a story, over erased values: a story written at run time
//! (by a binding to another language) builds them directly, and a typed
//! [`Story`](super::Story) lowers each of its steps into one.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use std::fmt::{self};
use std::rc::Rc;

use super::render::render;
use super::{Dialect, Reach, RustDialect, Step};

pub(crate) use reads::{answered, checked, rows_of};
pub(super) use revisions::RewriteStep;

/// The steps of a story, each naming the system's blocks by name and its
/// values as [`Val`](crate::dynamic::Val)s: the by-name face of a
/// [`Story`](crate::story::Story), and the story a model defined at run time
/// is specified by. Nothing runs until a driver runs it, in a fresh session
/// of it.
///
/// It names an aggregate instance by its stream ([`StreamRef::aggregate`](crate::block::StreamRef::aggregate)),
/// a view, a stream, a query or a saga by its name, an operation by its
/// [`OperationRef`](crate::dynamic::OperationRef) and a service by its name. A name finds only a block
/// declared without a Rust type (in a [`ModelSpec`](crate::dynamic::ModelSpec)):
/// a typed block is a typed story's to name.
///
/// A command is found by its tag ([`Message::tag`](crate::message::Message::tag)), as
/// upstream names a command by its `_tag`: `when` sends it to the
/// aggregate or the decision that lists a command of that name.
///
/// `rejected` and `replied` are checked against what the last `when` (or
/// `query`) answered, whatever it was: a dynamic story has no types to check
/// them against before it runs. Nor has it a reach: a step that looks
/// inside the model fails on a driver other than the model in memory, as it
/// runs.
#[must_use = "a story does nothing until a driver runs it"]
#[derive(Clone)]
pub struct DynStory {
    pub(crate) steps: Vec<Step>,
    /// How its reports and its `Display` write values.
    pub(crate) dialect: Rc<dyn Dialect>,
    /// What a run of it asserts of what it set off, while no step looks
    /// inside the model.
    reach: Reach,
}

impl fmt::Debug for DynStory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DynStory").finish_non_exhaustive()
    }
}

impl Default for DynStory {
    fn default() -> DynStory {
        DynStory::new()
    }
}

impl DynStory {
    /// A story with no steps yet, written in Rust, that asserts what it sets
    /// off as upstream's story does: on the model in memory, every committed
    /// event (`then`) and every real external call (`returned`, `failed`,
    /// `died`).
    pub(crate) fn new() -> DynStory {
        DynStory { steps: Vec::new(), dialect: Rc::new(RustDialect), reach: Reach::WhiteBox }
    }

    /// A story with no steps yet of what a client does and sees: on the
    /// model in memory, it asserts no committed event and no real external
    /// call, as a client sees none, until a step looks inside the model.
    pub(crate) fn black_box() -> DynStory {
        DynStory { reach: Reach::BlackBox, ..DynStory::new() }
    }

    pub(crate) fn step(mut self, step: Step) -> DynStory {
        self.steps.push(step);
        self
    }

    /// What a run of it asserts of what it set off.
    pub(crate) fn reach(&self) -> Reach {
        if self.steps.iter().any(Step::looks_inside) { Reach::WhiteBox } else { self.reach }
    }

    /// The story, written back as the steps that make it: a typed story's `Display`.
    pub(crate) fn written(&self) -> String {
        render(&self.steps, &*self.dialect)
    }
}

//! The steps of a story, over erased values: a story written at run time
//! (by a binding to another language) builds them directly, and a typed
//! [`Story`](super::Story) lowers each of its steps into one.

mod calls;
mod commands;
mod environment;
mod reads;
mod revisions;
mod sagas;

use crate::context::Provided;
use crate::driver::Driver;
use crate::dynamic::Name;
use crate::model::Services;
use crate::runtime::block_on;
use std::fmt::{self, Debug};
use std::rc::Rc;

use super::render::render;
use super::{Dialect, Halt, Probe, Reach, RustDialect, Step, Violation, probe_check};

pub(crate) use reads::{answered, checked, rows_of};
pub(super) use revisions::RewriteStep;

/// The steps of a story, each naming the system's blocks by name and its
/// values as [`Val`](crate::dynamic::Val)s: the by-name face of a
/// [`Story`](crate::story::Story), and the story a model defined at run time
/// is specified by. Nothing runs until [`run_on`](Self::run_on),
/// [`outcome_on`](Self::outcome_on) or [`check_on`](Self::check_on), each
/// on a driver, in a fresh session of it.
///
/// It names an aggregate instance by its stream ([`StreamRef::aggregate`](crate::dynamic::StreamRef::aggregate)),
/// a view, a stream, a query or a saga by its name, an operation by its
/// [`OperationRef`](crate::dynamic::OperationRef) and a service by its name. A name finds only a block
/// declared without a Rust type (in a [`ModelSpec`](crate::dynamic::ModelSpec)),
/// and only what a driver takes by that name ([`Key::named`](crate::dynamic::Key::named)):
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
///
/// Its `Display` writes it back as its steps (see [`Story`](crate::story::Story)).
#[must_use = "a story does nothing until it is run: end it with .check_on(&driver)"]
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
    pub fn new() -> DynStory {
        DynStory { steps: Vec::new(), dialect: Rc::new(RustDialect), reach: Reach::WhiteBox }
    }

    /// A story with no steps yet of what a client does and sees: on the
    /// model in memory, it asserts no committed event and no real external
    /// call, as a client sees none, until a step looks inside the model.
    pub fn black_box() -> DynStory {
        DynStory { reach: Reach::BlackBox, ..DynStory::new() }
    }

    /// Write its reports and its `Display` in another dialect: how values
    /// are shown, and what the steps a report suggests are called, as a
    /// story of a model defined in another language does.
    pub fn dialect(mut self, dialect: impl Dialect) -> DynStory {
        self.dialect = Rc::new(dialect);
        self
    }

    pub(crate) fn step(mut self, step: Step) -> DynStory {
        self.steps.push(step);
        self
    }

    /// What a run of it asserts of what it set off.
    pub(crate) fn reach(&self) -> Reach {
        if self.steps.iter().any(Step::looks_inside) { Reach::WhiteBox } else { self.reach }
    }

    /// The system holds `check` now: see [`Story::holds`](crate::story::Story::holds).
    /// Its probe names what it carries, `X` (a closure names its probe's
    /// type, `async |probe: &mut Probe<'_>|`), and asks with the services
    /// provided so far: a query of a context they lack dies, as the system does.
    pub fn holds<X: Provided>(
        self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_, X>) -> Result<(), Violation> + 'static,
    ) -> Self {
        self.step(Step::Holds { name: Name::new(name), check: probe_check(None, check) })
    }

    /// Provide a service by its name to every command and query after it
    /// (who is sending, say), as their middleware would: a callback reads
    /// it by its name with [`Cx::named`](crate::aggregate::Cx::named).
    /// Replaces an earlier value of that name.
    pub fn provide(self, service: impl Into<Name>, value: impl Debug + 'static) -> Self {
        let service = service.into();
        let shown = format!("{value:?}");
        let services = Services::default().with_named(service.clone(), Rc::new(value));
        self.step(Step::Provide { service, services, shown })
    }

    /// Run the story on a driver, in a fresh session of it. Await it on any
    /// executor when the driver or an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story; the
    /// session that could not start; or the first fault of a host's callback.
    pub async fn run_on<D: Driver>(&self, driver: &D) -> Result<(), Halt> {
        driver.run_story(self).await
    }

    /// [`run_on`](Self::run_on) on this thread.
    ///
    /// # Errors
    /// As [`run_on`](Self::run_on).
    pub fn outcome_on<D: Driver>(&self, driver: &D) -> Result<(), Halt> {
        block_on(self.run_on(driver))
    }

    /// Run the story on a driver on this thread, and panic with the report
    /// if it fails.
    ///
    /// # Panics
    /// When an expectation does not hold.
    #[track_caller]
    pub fn check_on<D: Driver>(&self, driver: &D) {
        if let Err(halt) = self.outcome_on(driver) {
            panic!("\n{halt}\n");
        }
    }
}

impl fmt::Display for DynStory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let dynamic = match self.reach {
            Reach::BlackBox => "DynStory::black_box()",
            Reach::WhiteBox => "DynStory::new()",
        };
        f.write_str(&render(&self.steps, dynamic, &*self.dialect))
    }
}

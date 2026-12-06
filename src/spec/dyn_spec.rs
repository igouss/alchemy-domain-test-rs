//! A spec over erased values: what a typed [`Spec`](super::Spec) lowers
//! into, what a spec of a system defined at run time is written with, and
//! what a verification can build from the commands it generated.

use crate::driver::{CommandRef, Driver};
use crate::dynamic::{Advance, ClockAt, Name, ServiceKey, Val};
use crate::runtime::block_on;
use crate::story::{Dialect, RustDialect, StoryFailure};
use std::fmt::{self, Debug};
use std::rc::Rc;

use super::render::render;
use super::run::run_spec;
use super::step::SpecStep;

/// The steps of a spec, each naming the system's commands and queries by
/// name and its values as [`Val`]s: the by-name face of a [`Spec`](crate::spec::Spec).
/// Nothing runs until [`run_on`](Self::run_on), [`outcome_on`](Self::outcome_on)
/// or [`check_on`](Self::check_on); each run starts a fresh session of the
/// driver, so one spec runs against any number of drivers.
///
/// A command is named by its tag ([`Message::tag`](crate::message::Message::tag)),
/// a query and a service by their names, as a
/// [`DynScenario`](crate::dynamic::DynScenario) names them: a driver finds
/// only what it handles by that name ([`CommandRef::named`],
/// [`QueryRef::named`](crate::driver::QueryRef::named)). `rejected` and
/// `replied` are checked against what the last `when` (or query)
/// answered, whatever it was: a dynamic spec has no types to check them
/// against before it runs.
///
/// Its `Display` writes it back as its steps (see [`Spec`](crate::spec::Spec)).
#[must_use = "a spec does nothing until it is run: end it with .check_on(&driver)"]
#[derive(Clone)]
pub struct DynSpec {
    pub(crate) steps: Vec<SpecStep>,
    /// How its reports and its `Display` write values.
    dialect: Rc<dyn Dialect>,
}

impl fmt::Debug for DynSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DynSpec").finish_non_exhaustive()
    }
}

impl Default for DynSpec {
    fn default() -> DynSpec {
        DynSpec {
            steps: Vec::new(),
            dialect: Rc::new(RustDialect),
        }
    }
}

impl DynSpec {
    /// A spec with no steps yet, written in Rust.
    pub fn new() -> DynSpec {
        DynSpec::default()
    }

    /// Write its reports and its `Display` in another dialect: how values
    /// are shown, as a story of a model defined in another language does.
    pub fn dialect(mut self, dialect: impl Dialect) -> DynSpec {
        self.dialect = Rc::new(dialect);
        self
    }

    pub(crate) fn step(mut self, step: SpecStep) -> DynSpec {
        self.steps.push(step);
        self
    }

    /// Set the system up: send a command, which must be accepted (its reply
    /// is not asserted). A rejection or a defect fails the spec here.
    pub fn setup(self, command: Val) -> Self {
        let named = CommandRef::named(command.tag().to_string());
        self.step(SpecStep::Setup {
            command: named,
            value: command,
        })
    }

    /// Send a command, whose outcome the next steps assert: a rejection
    /// must be asserted by the next step, or the spec fails.
    pub fn when(self, command: Val) -> Self {
        let named = CommandRef::named(command.tag().to_string());
        self.step(SpecStep::When {
            command: named,
            value: command,
        })
    }

    /// The last command (or query) was rejected with exactly this rejection.
    pub fn rejected(self, rejection: Val) -> Self {
        self.step(SpecStep::Rejected { rejection })
    }

    /// The last command's reply.
    pub fn replied(self, reply: Val) -> Self {
        self.step(SpecStep::Replied { reply })
    }

    /// Provide a service by its name to every command and query after it
    /// (who is sending, say), replacing one of that name.
    pub fn provide(self, service: impl Into<Name>, value: impl Debug + 'static) -> Self {
        let service = service.into();
        self.provide_on(service.clone(), ServiceKey::Named(service), value)
    }

    pub(crate) fn provide_on(
        self,
        service: Name,
        key: ServiceKey,
        value: impl Debug + 'static,
    ) -> Self {
        let value = Rc::new(value);
        self.step(SpecStep::Provide {
            service,
            key,
            value: value.clone(),
            shown: value,
        })
    }

    /// Set the system's clock: a time, or text that is not one, which fails
    /// the step saying so. A driver that does not control its clock fails it.
    pub fn clock(self, at: impl Into<ClockAt>) -> Self {
        self.step(SpecStep::Clock { at: at.into() })
    }

    /// Move the system's clock forward: back, or by something that is not
    /// a duration, fails the step. A driver that does not control its
    /// clock fails it.
    pub fn advance(self, by: impl Into<Advance>) -> Self {
        self.step(SpecStep::Advance { by: by.into() })
    }

    /// Run the spec against a driver, in a fresh session of it. Await it on
    /// any executor when the driver does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole spec; or
    /// the session that could not start.
    pub async fn run_on<D: Driver>(&self, driver: &D) -> Result<(), StoryFailure> {
        run_spec(&self.steps, driver, &*self.dialect).await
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

impl fmt::Display for DynSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&render(&self.steps, &*self.dialect))
    }
}

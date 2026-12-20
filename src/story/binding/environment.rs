use crate::block::Name;
use crate::driver::Driver;
use crate::dynamic::Key;
use crate::model::Services;
use crate::story::{
    ClientStep, ComputedCarry, Dialect, DynStory, Halt, ModelStep, NotProvided, Provider, Sent,
    StaticCarry, Step,
};
use std::any::Any;
use std::fmt;
use std::rc::Rc;

impl DynStory {
    /// Write its reports and its `Display` in another dialect: how values
    /// are shown, and what the steps a report suggests are called, as a
    /// story of a model defined in another language does.
    pub(crate) fn dialect(mut self, dialect: impl Dialect) -> DynStory {
        self.dialect = Rc::new(dialect);
        self
    }

    /// Provide a service by its name to every command and query after it
    /// (who is sending, say), as their middleware would: a callback reads
    /// it by its name.
    /// Replaces an earlier value of that name.
    pub(crate) fn provide(self, service: impl Into<Name>, value: impl Any) -> Self {
        let service = service.into();
        let contexts = Services::default().with_named(service.clone(), Rc::new(value));
        self.step(Step::Client(ClientStep::Carry {
            carrier: service,
            carry: StaticCarry { contexts, replace_shown: None },
        }))
    }

    /// Run the story on a driver, in a fresh session of it. Await it on any
    /// executor when the driver or an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story; the
    /// session that could not start; or the first fault of a host's callback.
    pub(crate) async fn run_on<D: Driver>(&self, driver: &D) -> Result<(), Halt> {
        driver.run_story(self).await
    }

    /// Provide a service under its name, computed for each command, as a
    /// middleware computes it for each request. If `make` fails, the `when`
    /// fails, naming the service.
    pub(crate) fn provide_with<T: Any, E: fmt::Display + 'static>(
        self,
        service: impl Into<Name>,
        make: impl Fn(&Sent<'_>) -> Result<T, E> + 'static,
    ) -> Self {
        let service = service.into();
        let named = service.clone();
        let provider: Provider = Rc::new(move |sent| {
            let value = make(sent).map_err(|why| NotProvided::new(named.clone(), why))?;
            Ok(Rc::new(value) as Rc<dyn Any>)
        });
        let key = Key::named(service.clone());
        self.step(Step::Model(ModelStep::Carry {
            carrier: service,
            carry: ComputedCarry { overlay: Some((key, provider)) },
        }))
    }
}

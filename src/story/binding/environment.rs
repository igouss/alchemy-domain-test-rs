//! A story by name's steps that set what the model runs in: its dialect, the services it
//! provides by name, and how it runs.

use crate::block::Name;
use crate::driver::Driver;
use crate::dynamic::Key;
use crate::model::Services;
use crate::story::{Dialect, DynStory, Halt, NotProvided, Provider, Sent, Step};
use std::any::Any;
use std::fmt::{self, Debug};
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
    pub(crate) fn provide(self, service: impl Into<Name>, value: impl Debug + 'static) -> Self {
        let service = service.into();
        let shown = format!("{value:?}");
        let contexts = Services::default().with_named(service.clone(), Rc::new(value));
        let shown = Some(shown);
        self.step(Step::Carry { carrier: service, contexts, shown, beside: true, computed: None })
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
        self.step(Step::Carry {
            computed: Some((Key::named(service.clone()), provider)),
            carrier: service,
            contexts: Services::default(),
            shown: None,
            beside: true,
        })
    }
}

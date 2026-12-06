//! A dynamic story's steps that set what the model runs in: the clock,
//! the vault and services.

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::story::{Sent, Step};
use std::any::Any;
use std::rc::Rc;

use super::DynScenario;

impl DynScenario {
    /// Move the clock: later commands are stamped with it, and scheduled
    /// commands and saga sleeps that are now due fire. It only moves forward;
    /// a [`ClockAt::Invalid`] fails the step.
    pub fn clock(self, at: ClockAt) -> Self {
        self.step(Step::Clock { at })
    }

    /// Move the clock forward. [`Advance::Back`] and [`Advance::Invalid`]
    /// fail the step.
    pub fn advance(self, by: Advance) -> Self {
        self.step(Step::Advance { by })
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub fn shred(self, subject: impl Into<String>) -> Self {
        self.step(Step::Shred {
            subject: subject.into(),
        })
    }

    /// Provide a service to the commands that follow, under its name, as
    /// their middleware would: a callback reads it with
    /// [`Cx::service`](crate::aggregate::Cx::service) and [`ServiceKey::Named`].
    /// Replaces an earlier value of that name.
    pub fn provide(self, service: impl Into<Name>, value: impl Any) -> Self {
        let service = service.into();
        self.provide_on(service.clone(), ServiceKey::Named(service), Rc::new(value))
    }

    pub(in crate::story) fn provide_on(
        self,
        service: Name,
        key: ServiceKey,
        value: Rc<dyn Any>,
    ) -> Self {
        self.step(Step::Provide {
            service,
            key,
            value,
        })
    }

    /// Provide a service under its name, computed for each command, as a
    /// middleware computes it for each request. If `make` fails, the `when`
    /// fails, naming the service.
    pub fn provide_with<T: Any>(
        self,
        service: impl Into<Name>,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Self {
        let service = service.into();
        self.provide_with_on(service.clone(), ServiceKey::Named(service), make)
    }

    pub(in crate::story) fn provide_with_on<T: Any>(
        self,
        service: Name,
        key: ServiceKey,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Self {
        self.step(Step::ProvideWith {
            service,
            key,
            make: Rc::new(move |sent| make(sent).map(|value| Rc::new(value) as Rc<dyn Any>)),
        })
    }
}

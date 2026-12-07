//! A dynamic story's steps that set what the model runs in: the clock,
//! the vault and services.

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::story::{Sent, Step};
use std::any::Any;
use std::rc::Rc;

use super::DynStory;

impl DynStory {
    /// Move the clock to a time, or text that is not one, which fails the
    /// step saying so: later commands are stamped with it, and scheduled
    /// commands and saga sleeps that are now due fire. It only moves
    /// forward. A driver that does not control its clock fails the step.
    pub fn clock(self, at: impl Into<ClockAt>) -> Self {
        self.step(Step::Clock { at: at.into() })
    }

    /// Move the clock forward: back ([`Advance::Back`]), or by something
    /// that is not a duration ([`Advance::Invalid`]), fails the step. A
    /// driver that does not control its clock fails it.
    pub fn advance(self, by: impl Into<Advance>) -> Self {
        self.step(Step::Advance { by: by.into() })
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub fn shred(self, subject: impl Into<String>) -> Self {
        self.step(Step::Shred { subject: subject.into() })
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

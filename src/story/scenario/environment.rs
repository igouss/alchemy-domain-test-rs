//! A story's steps that set what the model runs in: the clock, the vault
//! and services.

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::message::short_type_name;
use crate::story::Sent;
use crate::time::Timestamp;
use std::rc::Rc;
use std::time::Duration;

use super::Scenario;

impl<Last> Scenario<Last> {
    /// Move the clock to a time: later commands are stamped with it, and
    /// scheduled commands and saga sleeps that are now due fire. It only
    /// moves forward: a time before the clock's fails the step.
    pub fn clock(self, at: Timestamp) -> Self {
        self.then_do(|steps| steps.clock(ClockAt::At(at)))
    }

    /// Move the clock forward by a duration.
    pub fn advance(self, by: Duration) -> Self {
        self.then_do(|steps| steps.advance(Advance::By(by)))
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub fn shred(self, subject: impl Into<String>) -> Self {
        self.then_do(|steps| steps.shred(subject))
    }

    /// Provide a service to the commands that follow, as their middleware
    /// would (for example the current actor). Replaces an earlier value of its type.
    pub fn provide<T: 'static>(self, service: T) -> Self {
        self.then_do(|steps| {
            steps.provide_on(
                Name::of_static(short_type_name::<T>()),
                ServiceKey::of::<T>(),
                Rc::new(service),
            )
        })
    }

    /// Provide a service computed for each command, as a middleware computes
    /// it for each request. If `make` fails, the `when` fails, naming the service.
    pub fn provide_with<T: 'static>(
        self,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Self {
        self.then_do(|steps| {
            steps.provide_with_on(
                Name::of_static(short_type_name::<T>()),
                ServiceKey::of::<T>(),
                make,
            )
        })
    }
}

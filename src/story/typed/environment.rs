//! A story's steps that set what the system runs in: the clock, the vault
//! and services.

use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::message::short_type_name;
use crate::story::{Sent, Story, WhiteBox};
use std::fmt::Debug;
use std::time::Duration;

impl<R, L> Story<R, L> {
    /// Move the clock to a time, a [`Timestamp`](crate::time::Timestamp) or
    /// its RFC 3339 text (`"2026-01-02T09:00:00Z"`, or a date): later
    /// commands are stamped with it, and scheduled commands and saga sleeps
    /// that are now due fire. It only moves forward: a time before the
    /// clock's fails the step, as do text that is not a time and a driver
    /// that does not control its clock.
    pub fn clock(self, at: impl Into<ClockAt>) -> Story<R, L> {
        self.then_do(|steps| steps.clock(at))
    }

    /// Move the clock forward by a duration, and let what falls due by then
    /// run. A driver that does not control its clock fails the step.
    pub fn advance(self, by: Duration) -> Story<R, L> {
        self.then_do(|steps| steps.advance(Advance::By(by)))
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub fn shred(self, subject: impl Into<String>) -> Story<WhiteBox, L> {
        self.then_do(|steps| steps.shred(subject))
    }

    /// Provide a service to every command and query after it, as their
    /// middleware would (who is sending, say). Replaces an earlier value of
    /// its type.
    pub fn provide<T: Debug + 'static>(self, service: T) -> Story<R, L> {
        self.then_do(|steps| {
            steps.provide_on(
                Name::of_static(short_type_name::<T>()),
                ServiceKey::of::<T>(),
                service,
            )
        })
    }

    /// Provide a service computed for each command, as a middleware computes
    /// it for each request, from the command and the instances it is for. If
    /// `make` fails, the `when` fails, naming the service.
    pub fn provide_with<T: 'static>(
        self,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Story<WhiteBox, L> {
        self.then_do(|steps| {
            steps.provide_with_on(
                Name::of_static(short_type_name::<T>()),
                ServiceKey::of::<T>(),
                make,
            )
        })
    }
}

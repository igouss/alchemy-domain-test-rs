//! A typed spec's steps about commands (`setup`, `when`, `replied`,
//! `rejected`) and about what the system runs in (`provide`, `clock`,
//! `advance`), each lowered into its [`DynSpec`](crate::dynamic::DynSpec)'s.

use crate::aggregate::Command;
use crate::driver::CommandRef;
use crate::dynamic::{Advance, ClockAt, Name, ServiceKey, Val};
use crate::message::short_type_name;
use crate::story::After;
use crate::time::Timestamp;
use std::fmt::Debug;
use std::time::Duration;

use super::Spec;
use super::step::SpecStep;

impl<C: Command> Spec<After<C>> {
    /// The last command was accepted with exactly this reply.
    pub fn replied(self, reply: C::Reply) -> Spec {
        self.then_do(|steps| steps.replied(Val::new(reply)))
    }

    /// The last command was rejected with exactly this rejection.
    pub fn rejected(self, rejection: C::Rejection) -> Spec {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

impl<Last> Spec<Last> {
    /// Set the system up: send a command, which must be accepted (its reply
    /// is not asserted). A rejection or a defect fails the spec here.
    pub fn setup<C: Command>(self, command: C) -> Spec {
        self.then_do(|steps| {
            steps.step(SpecStep::Setup {
                command: CommandRef::of::<C>(),
                value: Val::new(command),
            })
        })
    }

    /// Send a command, whose reply or rejection the next steps assert. One
    /// rejected must be asserted by the next step, or the spec fails; one
    /// that dies fails the spec here.
    pub fn when<C: Command>(self, command: C) -> Spec<After<C>> {
        self.then_do(|steps| {
            steps.step(SpecStep::When {
                command: CommandRef::of::<C>(),
                value: Val::new(command),
            })
        })
    }

    /// Provide a service to every command and query after it (who is
    /// sending, say), replacing one of its type, as a request's middleware
    /// would.
    pub fn provide<T: Debug + 'static>(self, service: T) -> Spec {
        self.then_do(|steps| {
            steps.provide_on(
                Name::of_static(short_type_name::<T>()),
                ServiceKey::of::<T>(),
                service,
            )
        })
    }

    /// Set the system's clock, and let what falls due by then run. A
    /// driver that does not control its clock fails the step.
    pub fn clock(self, at: Timestamp) -> Spec {
        self.then_do(|steps| steps.clock(ClockAt::At(at)))
    }

    /// Move the system's clock forward, and let what falls due by then run.
    /// A driver that does not control its clock fails the step.
    pub fn advance(self, by: Duration) -> Spec {
        self.then_do(|steps| steps.advance(Advance::By(by)))
    }
}

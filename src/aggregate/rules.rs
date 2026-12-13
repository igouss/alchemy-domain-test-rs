//! An aggregate's rules: what no state may be ([`Invariant`]), and what no
//! command may do ([`Transition`]), read over the [`Step`] it took.

use crate::dynamic::Key;
use crate::model::{Services, Written};
use crate::{Aggregate, Command};
use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::fmt;

/// A rule every state of an aggregate keeps, written with [`rule!`](crate::rule),
/// as in [the crate's example](crate#examples).
#[derive(Debug)]
#[non_exhaustive]
pub struct Invariant<S> {
    /// How a report names the rule when a state breaks it: `NeverOverdrawn`.
    pub name: &'static str,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    /// Whether a state keeps the rule: `false` breaks it.
    pub holds: fn(&S) -> bool,
}

impl<S> Invariant<S> {
    /// The rule `name`, kept by every state `holds` is `true` of.
    #[must_use]
    pub fn new(name: &'static str, holds: Written<fn(&S) -> bool>) -> Self {
        Invariant { name, source: holds.source, holds: holds.holds }
    }
}

/// A rule every step of an aggregate keeps: what no command may do
/// (upstream's `transitions`). It is written with [`rule!`](crate::rule).
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::aggregate::{Step, Transition};
/// # use bank_domain::{Account, AccountState, WithdrawMoney};
/// let rule = Transition::<Account>::new(
///     "MoneyLeavesOnlyByWithdrawal",
///     rule!(|step: &Step<'_, Account>| match (step.before(), step.after()) {
///         (AccountState::Open(before), AccountState::Open(after)) => {
///             after.balance >= before.balance || step.command::<WithdrawMoney>().is_some()
///         }
///         _ => true,
///     }),
/// );
/// # assert_eq!(rule.name, "MoneyLeavesOnlyByWithdrawal");
/// ```
#[non_exhaustive]
pub struct Transition<A: Aggregate> {
    /// How a report names the rule when a step breaks it: `MoneyLeavesOnlyByWithdrawal`.
    pub name: &'static str,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    /// Whether a step keeps the rule: `false` breaks it.
    pub holds: fn(&Step<'_, A>) -> bool,
}

impl<A: Aggregate> Transition<A> {
    /// The rule `name`, kept by every step `holds` is `true` of.
    #[must_use]
    pub fn new(name: &'static str, holds: Written<fn(&Step<'_, A>) -> bool>) -> Self {
        Transition { name, source: holds.source, holds: holds.holds }
    }
}

impl<A: Aggregate> fmt::Debug for Transition<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transition").field("name", &self.name).finish_non_exhaustive()
    }
}

/// One step an instance took (upstream's `Transition`). The command is
/// whichever recorded the events: one of the aggregate's own, or a decision's.
/// See [`Transition`'s example](crate::aggregate::Transition#examples).
pub struct Step<'a, A: Aggregate> {
    before: &'a A::State,
    after: &'a A::State,
    taken: &'a dyn StepInputs<A::Event>,
}

impl<'a, A: Aggregate> Step<'a, A> {
    #[must_use]
    pub(crate) fn new(
        before: &'a A::State,
        after: &'a A::State,
        taken: &'a dyn StepInputs<A::Event>,
    ) -> Self {
        Step { before, after, taken }
    }

    /// The state the command met.
    #[must_use]
    pub fn before(&self) -> &'a A::State {
        self.before
    }

    /// The state its events left.
    #[must_use]
    pub fn after(&self) -> &'a A::State {
        self.after
    }

    /// The command, when it is a `C`: `step.command::<WithdrawMoney>()`.
    #[must_use]
    pub fn command<C: Command>(&self) -> Option<&'a C> {
        self.taken.command(TypeId::of::<C>())?.downcast_ref()
    }

    /// The events the command recorded on the instance, in order.
    #[must_use]
    pub fn events(&self) -> &'a [A::Event] {
        self.taken.events()
    }

    /// A request context the command was sent with (its middleware's, or a
    /// story's `provide`): `None` without one, as for a command that does not
    /// declare it. `decide` reads what its command declares with
    /// [`Cx::context`](crate::Cx::context).
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&'a T> {
        self.taken.service(&Key::service::<T>())?.downcast_ref()
    }
}

impl<A: Aggregate> fmt::Debug for Step<'_, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Step")
            .field("before", self.before)
            .field("after", self.after)
            .finish_non_exhaustive()
    }
}

/// What a [`Step`] was taken with besides its states, read as a rule asks
/// for each part: a model hands its rules what the step was taken with
/// ([`Taken`]), and a prover makes each part fresh as a rule reads it.
pub(crate) trait StepInputs<E> {
    fn command(&self, ty: TypeId) -> Option<&dyn Any>;

    fn events(&self) -> &[E];

    fn service(&self, key: &Key) -> Option<&dyn Any>;
}

pub(crate) struct Taken<'a, E> {
    /// The command decided, as its own type, which `Step::command` downcasts.
    pub(crate) command: &'a dyn Any,
    pub(crate) events: &'a [E],
    /// The services the command was sent with, its request contexts among them.
    pub(crate) services: &'a Services,
}

impl<E> StepInputs<E> for Taken<'_, E> {
    fn command(&self, ty: TypeId) -> Option<&dyn Any> {
        (self.command.type_id() == ty).then_some(self.command)
    }

    fn events(&self) -> &[E] {
        self.events
    }

    fn service(&self, key: &Key) -> Option<&dyn Any> {
        self.services.service(key)
    }
}

impl<E: fmt::Debug> fmt::Debug for Taken<'_, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Taken").field("events", &self.events).finish_non_exhaustive()
    }
}

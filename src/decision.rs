//! Decisions (upstream's `Domain.Decision`, Decision.ts).
//!
//! # Examples
//!
//! A transfer that debits one account and credits the other, or neither:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::decision::{Decision, DecisionReplies, DecisionStep, DecisionTransition, Slot};
//! #
//! # #[derive(Clone, Debug, PartialEq, Message)]
//! # pub enum AccountEvent {
//! #     Deposited { amount: i64 },
//! #     TransferSent { to: String, amount: i64 },
//! #     TransferReceived { from: String, amount: i64 },
//! # }
//! #
//! # #[derive(Clone, Debug, Default, PartialEq, Message)]
//! # pub struct Balance { pub balance: i64 }
//! #
//! # #[derive(Debug, Block)]
//! # pub struct Account;
//! #
//! # impl Aggregate for Account {
//! #     type State = Balance;
//! #     type Event = AccountEvent;
//! #     type Commands = ();
//! #     fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
//! #         let balance = match event {
//! #             AccountEvent::Deposited { amount } | AccountEvent::TransferReceived { amount, .. } => {
//! #                 account.balance + amount
//! #             }
//! #             AccountEvent::TransferSent { amount, .. } => account.balance - amount,
//! #         };
//! #         Balance { balance }
//! #     }
//! # }
//! #
//! # #[derive(Clone, Debug, PartialEq, Message)]
//! # pub struct InsufficientFunds { pub balance: i64 }
//! #
//! #[derive(Clone, Debug, PartialEq, Message, Command)]
//! #[command(rejection = InsufficientFunds, reply = Balance)]
//! pub struct TransferMoney { pub from: String, pub to: String, pub amount: i64 }
//!
//! #[derive(Debug)]
//! pub struct Transfer;
//!
//! impl Decision for Transfer {
//!     type Command = TransferMoney;                  // it is named after its command
//!     type Reads = (Slot<Account>, Slot<Account>);   // a Vec<Slot<A>> for several, a tuple of up to 6
//!     fn reads(cmd: &TransferMoney) -> (String, String) {
//!         (cmd.from.clone(), cmd.to.clone())         // an id per slot
//!     }
//!     fn decide((from, to): &mut Self::Reads, cmd: &TransferMoney, _: &Cx<'_>) -> Result<(), InsufficientFunds> {
//!         let balance = from.state().balance;
//!         if cmd.amount > balance {
//!             return Err(InsufficientFunds { balance });
//!         }
//!         from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
//!         to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
//!         Ok(())
//!     }
//!     fn transitions() -> Vec<DecisionTransition<Self>> {   // rules over the instances together
//!         vec![DecisionTransition::new(
//!             "MoneyIsConserved",
//!             rule!(|step: &DecisionStep<'_, Self>| {
//!                 let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
//!                 total(step.after()) == total(step.before())
//!             }),
//!         )]
//!     }
//! }
//!
//! impl DecisionReplies for Transfer {                // its command declares a reply
//!     fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
//!         from.state().clone()
//!     }
//! }
//!
//! let bank = Model::builder("Bank").aggregate(Account).decision(Transfer).build()?;
//! let (a, b) = (Account::at("a"), Account::at("b"));
//! let transfer = |amount| TransferMoney { from: "a".into(), to: "b".into(), amount };
//! Story::new()
//!     .given(&a, [AccountEvent::Deposited { amount: 10 }])
//!     .when(transfer(4))
//!     .then(&a, [AccountEvent::TransferSent { to: "b".into(), amount: 4 }])
//!     .then(&b, [AccountEvent::TransferReceived { from: "a".into(), amount: 4 }])
//!     .replied(Balance { balance: 6 })
//!     .when(transfer(7))
//!     .rejected(InsufficientFunds { balance: 6 })
//!     .check_on(&InMemory::new(bank));
//! # Ok::<(), DefinitionError>(())
//! ```

use crate::Block;
use crate::Command;
use crate::aggregate::Ref;
use crate::block::Name;
use crate::context::{Context, sent_without};
use crate::dynamic::{DecisionSpec, Fault, ReadsVal, SlotVal, StepVal, Val};
use crate::message::typed;
use crate::model::{Services, Written};
use crate::verify::InvariantViolation;
use crate::{Aggregate, Cx};
use std::any::TypeId;
use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

/// A command decided against several aggregate instances at once. Every
/// event commits, or none does: a transfer never debits one account without
/// crediting the other.
///
/// A decision keeps no state of its own. Each instance folds what is recorded
/// on it with its own `evolve`, so views, projections and policies see those
/// events like any other, and each aggregate's rules hold of them.
///
/// A decision can record only on what it read: an unread instance has no
/// slot. The model hosts it with [`decision`](crate::model::ModelBuilder::decision),
/// and sends its command to it. See [the module's example](crate::decision#examples).
pub trait Decision: 'static {
    /// The command it decides, which names it, as upstream's command names
    /// its decision: `Decision.make(TransferMoney, ..)` is `TransferMoney`.
    type Command: Command + RepliedBy<Self>;
    /// The instances it reads: a [`Slot`] per instance, a `Vec` of them for
    /// several of one aggregate, or a tuple of those, as
    /// `(Slot<Account>, Slot<Account>)`.
    type Reads: Reads;

    /// The ids of the instances a command involves, one per slot of
    /// [`Reads`](Self::Reads): `(cmd.from.clone(), cmd.to.clone())`.
    fn reads(command: &Self::Command) -> <Self::Reads as Reads>::Keys;

    /// Decide the command against every instance it read: record events on
    /// them with [`Slot::record`] (none at all is an accepted no-op), or
    /// refuse it. Pure, like an aggregate's `decide`: it reads the states,
    /// the command, the clock and what the command's middleware provided.
    ///
    /// # Errors
    /// The rejection the command is refused with: nothing is recorded.
    fn decide(
        reads: &mut Self::Reads,
        command: &Self::Command,
        cx: &Cx<'_, <Self::Command as Command>::Context>,
    ) -> Result<(), <Self::Command as Command>::Rejection>;

    /// What every step it takes keeps, about the instances together, which
    /// no one aggregate's rule can say: that a transfer takes from one
    /// account what it gives the other (upstream's decision `transitions`).
    /// As upstream's, nothing holds a command to them as it is decided:
    /// `Verify` holds every step that records an event to them.
    #[must_use]
    fn transitions() -> Vec<DecisionTransition<Self>>
    where
        Self: Sized,
    {
        Vec::new()
    }
}

/// A rule every step of a decision keeps, written with [`rule!`](crate::rule): see
/// [`Decision::transitions`]. See [the module's example](crate::decision#examples).
#[derive(Debug)]
#[non_exhaustive]
pub struct DecisionTransition<D: Decision> {
    /// How a report names the rule when a step breaks it.
    pub name: &'static str,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    /// Whether a step of the decision keeps the rule: `false` breaks it.
    pub holds: fn(&DecisionStep<'_, D>) -> bool,
}

impl<D: Decision> Clone for DecisionTransition<D> {
    fn clone(&self) -> Self {
        DecisionTransition { name: self.name, source: self.source.clone(), holds: self.holds }
    }
}

impl<D: Decision> DecisionTransition<D> {
    /// The rule `name`, kept by every step `holds` is `true` of.
    #[must_use]
    pub fn new(name: &'static str, holds: Written<fn(&DecisionStep<'_, D>) -> bool>) -> Self {
        DecisionTransition { name, source: holds.source, holds: holds.holds }
    }
}

/// One step a decision took (upstream's decision `Transition`). It reads as
/// an aggregate's [`Step`](crate::aggregate::Step) does.
/// See [the module's example](crate::decision#examples).
#[derive(Debug)]
pub struct DecisionStep<'a, D: Decision> {
    before: &'a D::Reads,
    after: &'a D::Reads,
    command: &'a D::Command,
    events: &'a [Val],
    services: &'a Services,
}

impl<D: Decision> DecisionStep<'_, D> {
    /// Each instance as the decision read it.
    #[must_use]
    pub fn before(&self) -> &D::Reads {
        self.before
    }

    /// Each instance as it is after the events.
    #[must_use]
    pub fn after(&self) -> &D::Reads {
        self.after
    }

    /// The command the decision decided on this step.
    #[must_use]
    pub fn command(&self) -> &D::Command {
        self.command
    }

    /// A request context the command was sent with (its middleware's, or a
    /// story's `provide`): `None` without one, as for a command that does not
    /// declare it. `decide` reads what its command declares with [`Cx::context`].
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.services.get()
    }

    /// The events it recorded that are `A`'s, in order.
    #[must_use]
    pub fn events_of<A: Aggregate>(&self, _: A) -> Vec<A::Event> {
        (self.events.iter()).filter_map(|event| event.downcast_ref::<A::Event>().cloned()).collect()
    }
}

mod sealed {
    use super::{
        AggregateList, Fault, InvariantViolation, Log, Name, SlotReader, StepFoldError, Val,
    };
    use std::fmt;

    /// What a decision reads: one instance (`Slot<A>`), any number of one
    /// aggregate's (`Vec<Slot<A>>`), or a tuple of up to six of those (nested
    /// for more). These are all: the aggregates a decision reads come from its
    /// `Reads` type, so what the model checks it hosts and what the decision
    /// reads cannot differ. A slot is named where `decide` takes the tuple apart:
    /// `(from, to): &mut Self::Reads`.
    pub trait Reads: Sized + 'static {
        /// The ids that name the instances: a `String` for a slot, a
        /// `Vec<String>` for a `Vec` of them, a tuple for a tuple.
        type Keys: Clone;

        /// Every aggregate it may read: the model checks it hosts each one.
        fn aggregates(list: &mut AggregateList);

        /// List each instance `keys` names, by aggregate name and id, in order.
        fn names(keys: Self::Keys, out: &mut Vec<(Name, String)>);

        /// Read the instances `keys` names.
        ///
        /// # Errors
        /// Returns a [`Fault`] when the runtime handed fewer instances or a state of another type.
        fn read(keys: Self::Keys, reader: &mut SlotReader<'_>) -> Result<Self, Fault>;

        /// The concrete aggregate states matching each slot in `Self`:
        /// `A::State` for `Slot<A>`, `Vec<A::State>` for `Vec<Slot<A>>`, and
        /// a tuple of states for a tuple of slots.
        type States: Clone + fmt::Debug;

        /// Check every aggregate's invariants against `states`.
        ///
        /// # Errors
        /// Returns the first broken aggregate invariant.
        fn check_invariants(states: &Self::States) -> Result<(), InvariantViolation>;

        /// Build slots from `keys` and initial `states` for single-step
        /// checking, recording into `log`.
        fn build_step(
            keys: Self::Keys,
            states: &Self::States,
            log: &Log,
            next_read: &mut usize,
            slots_meta: &mut Vec<(Name, String)>,
        ) -> Self;

        /// Fold recorded events from `log` onto `before`, returning the
        /// resulting `Self` and `Self::States` and checking every aggregate's
        /// invariants.
        ///
        /// # Errors
        /// Returns the first broken aggregate invariant or unsealed event.
        fn fold_step(
            before: &Self,
            events: &[(usize, Val)],
            slots_meta: &[(Name, String)],
            now: crate::Timestamp,
            command_id: &str,
        ) -> Result<(Self, Self::States), StepFoldError>;
    }
}

pub(crate) use sealed::Reads;

/// The concrete aggregate states corresponding to a [`Decision`]'s
/// [`Reads`](Decision::Reads) shape: `A::State` for `Slot<A>`, `Vec<A::State>`
/// for `Vec<Slot<A>>`, and a tuple of states for a tuple of slots.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
pub type DecisionStates<D> = <<D as Decision>::Reads as Reads>::States;

mod reading;
mod reads;
mod reply;

pub(crate) use reads::{StepFoldError, check_decision_invariants_inner, check_decision_step_inner};
pub use reply::DecisionReplies;
use reply::RepliedBy;

use reading::{AggregateList, Log, SlotReader};

/// One instance a decision read. In [`DecisionReplies::reply`], its state and version are as
/// they are after the decision's events. Two slots of one instance are one
/// instance: each sees what the decision read, and what either records
/// commits on it, in the order recorded.
/// See [the module's example](crate::decision#examples).
pub struct Slot<A: Aggregate> {
    id: String,
    state: A::State,
    version: u64,
    /// The read's place among the reader's.
    read: usize,
    log: Option<Log>,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Aggregate> Slot<A> {
    /// The id of the instance read: `a-1` of `Account/a-1`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The instance read, to name it as any other [`Ref`] does.
    #[must_use]
    pub fn instance(&self) -> Ref<A> {
        Ref::new(self.id.clone())
    }

    /// Its state: `State::default()` for one that has never committed.
    #[must_use]
    pub fn state(&self) -> &A::State {
        &self.state
    }

    /// Its version: how many events it holds (`0` for one that has never committed).
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Record an event on the instance. It folds it with its own `evolve`
    /// when the command commits.
    pub fn record(&mut self, event: A::Event) {
        if let Some(log) = &self.log {
            log.borrow_mut().push((self.read, Val::new(event)));
        }
    }
}

impl<A: Aggregate> fmt::Debug for Slot<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot")
            .field("instance", &self.instance())
            .field("state", &self.state)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

pub(crate) fn decision_spec<D: Decision>() -> DecisionSpec {
    let mut list = AggregateList::default();
    D::Reads::aggregates(&mut list);
    let name = <D::Command as Block>::NAME;
    let spec = DecisionSpec::new(
        name,
        |command: &Val| {
            let command = typed::<D::Command>(command, "a command")?;
            let mut names = Vec::new();
            D::Reads::names(D::reads(command), &mut names);
            Ok(names)
        },
        |recording: &mut ReadsVal, command: &Val, cx: &Cx<'_>| {
            let command = typed::<D::Command>(command, "a command")?;
            let cx = cx
                .declaring::<<D::Command as Command>::Context>()
                .map_err(|missing| Fault::new(sent_without(name, &missing).to_string()))?;
            let log = Log::default();
            let mut reader = SlotReader::new(recording.reads(), Some(log.clone()));
            let mut slots = D::Reads::read(D::reads(command), &mut reader)?;
            let decided = D::decide(&mut slots, command, &cx).map_err(Val::new);
            if decided.is_ok() {
                recording.extend(log.take());
            }
            Ok(decided)
        },
        |after: &[SlotVal], _: &[Val], command: &Val| {
            let command = typed::<D::Command>(command, "a command")?;
            let mut reader = SlotReader::new(after, None);
            let slots = D::Reads::read(D::reads(command), &mut reader)?;
            Ok(Val::new(<D::Command as RepliedBy<D>>::reply(&slots, command)))
        },
    );
    let spec = D::transitions().into_iter().fold(spec, |spec, rule| {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |step: &StepVal<'_, [SlotVal]>| {
            let command = typed::<D::Command>(step.command, "a command")?;
            let slots = |reads: &[SlotVal]| {
                let mut reader = SlotReader::new(reads, None);
                D::Reads::read(D::reads(command), &mut reader)
            };
            Ok(holds(&DecisionStep {
                before: &slots(step.before)?,
                after: &slots(step.after)?,
                command,
                events: step.events,
                services: step.services,
            }))
        });
        spec.transition(rule.name, written)
    });
    DecisionSpec {
        command_ty: Some(TypeId::of::<D::Command>()),
        aggregates: list.0,
        ..spec.context(<D::Command as Command>::Context::declared())
    }
}

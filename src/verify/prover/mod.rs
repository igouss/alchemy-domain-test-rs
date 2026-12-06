//! The prover interface: proofs, as `Verify` takes them from a prover, of
//! what the prover says of each rule of an aggregate against each command,
//! and of each command.
//!
//! This crate proves nothing itself, and has no solver. A prover (the
//! `alchemy-domain-prove` crate) implements [`Prover`] and is handed to
//! [`Verify::prove`](crate::verify::Verify::prove); `Verify` without one behaves as
//! it would otherwise: every rule is at best `Checked`. A prover walks the
//! commands an aggregate lists through [`SymbolicCommands`].

pub use crate::aggregate::list::{EachSymbolicCommand, SymbolicCommands};
pub use proof::{CommandProof, Fits, Proof, Row, RuleProof};
pub use unproved::{Gap, Unproved};
pub use verdict::{ContextValue, Counterexample, Death, Site, Verdict};

mod proof;
mod unproved;
mod verdict;

pub use crate::spec::render::clock_step;

use super::Action;
use crate::message::short_type_name;
use std::any::{Any, TypeId};

/// What a panic says, as a [`Death`] reports it: its message, when it is one.
#[must_use]
pub fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "a panic with a payload that is not a string".to_string()
    }
}

/// Proves the rules of one aggregate, for [`Verify::prove`](crate::verify::Verify::prove).
pub trait Prover {
    /// The aggregate whose rules it proves: its `NAME`.
    fn aggregate(&self) -> &'static str;

    /// Prove each invariant and transition against each command the
    /// aggregate lists, from every state the invariants allow. `Verify`
    /// checks the proof against the model: a command of the aggregate with
    /// no [`CommandProof`], or with no [`Row`] in a rule, leaves that rule
    /// unproved ([`Gap::Command`]). `Prove` takes them from `Aggregate::Commands`.
    fn prove(&self) -> Proven;

    /// What each invariant and transition of the aggregate means, by the
    /// rule's name: what a lock file keeps, and [`compare`](Self::compare) reads back.
    fn meanings(&self) -> Vec<(&'static str, Meaning)>;

    /// Whether the aggregate's rules now allow a state that `locked`, the
    /// meaning [`meanings`](Self::meanings) gave `rule` when it was locked, refuses.
    fn compare(&self, rule: &str, locked: &str) -> Comparison;
}

/// What a prover gives [`Verify`](crate::verify::Verify): the proof, and the
/// commands its counterexamples send.
#[derive(Debug)]
pub struct Proven {
    pub proof: Proof,
    /// The command of each counterexample the real code confirmed, at the
    /// time it broke the rule ([`Action::at`]): `Verify` sends it too, so
    /// that a rule it breaks from a state a sequence reaches is broken there,
    /// with a story.
    pub counterexamples: Vec<Action>,
}

/// What a rule means, as a lock file keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Meaning {
    /// The text [`Prover::compare`] reads back.
    Read(String),
    /// The prover cannot read the rule, for this reason: a lock keeps it by name only.
    Unread(String),
}

/// How a rule stands against the meaning it was locked with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// Every state the rules allow now is one the locked rule allows.
    Kept,
    /// A state the rules allow now, which the locked rule refuses.
    Weaker {
        state: String,
    },
    Unknown(String),
}

/// A request context a proof varies: absent, or any value of its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextType {
    pub id: TypeId,
    pub name: &'static str,
}

impl ContextType {
    /// The context of type `T`, named as a report shows it: `CurrentActor`.
    #[must_use]
    pub fn of<T: 'static>() -> ContextType {
        ContextType {
            id: TypeId::of::<T>(),
            name: short_type_name::<T>(),
        }
    }
}

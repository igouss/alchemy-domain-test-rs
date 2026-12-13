//! What `Verify` takes from a prover: a proof of each rule of an aggregate against each command,
//! and what each rule means, as a lock file keeps it. The `prove` feature's `Prove` is one.

use super::Action;
use crate::prove::Proof;
use std::any::Any;

/// What a panic says, as a [`Death`](crate::prove::Death) reports it: its message, when it is one.
#[must_use]
pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "a panic with a payload that is not a string".to_string()
    }
}

/// Proves the rules of one aggregate, for `Verify`: the `prove` feature's `Prove`, or a test's.
pub(crate) trait Prover {
    /// The aggregate whose rules it proves: its `NAME`.
    fn aggregate(&self) -> &'static str;

    /// Prove each invariant and transition against each command the
    /// aggregate lists, from every state the invariants allow. `Verify`
    /// checks the proof against the model: a command of the aggregate with
    /// no [`CommandProof`](crate::prove::CommandProof), or with no [`Row`](crate::prove::Row) in a rule, leaves that rule
    /// unproved ([`Gap::Command`](crate::prove::Gap::Command)). `Prove` takes them from `Aggregate::Commands`.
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
pub(crate) struct Proven {
    /// What the prover says of the aggregate: each command, and each rule against each.
    pub(crate) proof: Proof,
    /// The command of each counterexample the real code confirmed, at the
    /// time it broke the rule ([`Action::at`]): `Verify` sends it too, so
    /// that a rule it breaks from a state a sequence reaches is broken there,
    /// with a story.
    pub(crate) counterexamples: Vec<Action>,
}

/// What a rule means, as a lock file keeps it: the text [`Prover::compare`] reads back, or why
/// the prover cannot read the rule, and a lock keeps it as it is written only.
pub(crate) type Meaning = Result<String, String>;

/// How a rule stands against the meaning it was locked with: `Ok(None)` when every state the
/// rules allow now is one the locked rule allows; `Ok(Some(state))` for a state they allow now
/// that the locked rule refuses, as the lock's failure shows it; or why whether it says as much
/// is not known.
pub(crate) type Comparison = Result<Option<String>, String>;

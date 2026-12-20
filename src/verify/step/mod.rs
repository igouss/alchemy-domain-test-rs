//! Pure single-step rule checkers for aggregates, decisions, rewrites, and
//! compactions.
//!
//! These functions run domain code directly on plain Rust values, with no
//! runtime, no solver, and no external verifier dependency. They are designed
//! to be called from plain unit tests, property tests (`proptest`), fuzzers
//! (`bolero`), or formal verification harnesses (`kani`).

mod blocks;

pub use blocks::{
    check_compaction_step, check_compaction_step_catching, check_decision_invariants,
    check_decision_step, check_decision_step_catching, check_rewrite_step,
    check_rewrite_step_catching,
};

use super::RuleId;
use super::search::panic_message;
use crate::aggregate::{Step, Taken};
use crate::block::Name;
use crate::message::value::code;
use crate::{Aggregate, Command, Cx, Envelope, Handles, Message, Timestamp};
use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// What kind of rule or safety property was broken during a single-step check.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StepViolationKind {
    /// An aggregate invariant returned `false`.
    Invariant(RuleId),
    /// An aggregate transition returned `false`.
    Transition(RuleId),
    /// A decision transition returned `false`.
    DecisionTransition(RuleId),
    /// A recorded or rewritten event held an unsealed [`Sealed`](crate::vault::Sealed) value.
    Unsealed {
        /// The aggregate, rewrite, or compaction that emitted the event.
        block: Name,
        /// The event's tag.
        event: String,
        /// The subject whose value was never sealed.
        subject: String,
    },
    /// Refolding a compaction roll-up did not reproduce the starting state.
    LossyCompaction {
        /// The compaction block name.
        compaction: Name,
    },
    /// Domain code panicked inside a `*_catching` step checker.
    Panicked {
        /// The aggregate, decision, rewrite, or compaction that panicked.
        block: Name,
    },
}

impl fmt::Display for StepViolationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepViolationKind::Invariant(rule)
            | StepViolationKind::Transition(rule)
            | StepViolationKind::DecisionTransition(rule) => rule.fmt(f),
            StepViolationKind::Unsealed { block, .. } => write!(f, "{block}.Unsealed"),
            StepViolationKind::LossyCompaction { compaction } => {
                write!(f, "{compaction}.Lossless")
            }
            StepViolationKind::Panicked { block } => write!(f, "{block}.NeverDies"),
        }
    }
}

/// An aggregate invariant broken by a standalone state (with no command or story step).
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct InvariantViolation {
    /// The invariant that returned `false`.
    pub rule: RuleId,
    /// A human-readable description of the state that broke the invariant.
    pub detail: String,
}

impl InvariantViolation {
    /// Attach a `Story`-style counterexample snippet to convert this into a [`StepViolation`].
    #[must_use]
    pub fn into_step(self, story: String) -> StepViolation {
        StepViolation { kind: StepViolationKind::Invariant(self.rule), detail: self.detail, story }
    }
}

impl fmt::Display for InvariantViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.detail)
    }
}

impl Error for InvariantViolation {}

/// A rule broken during a single-step check, with its `Story`-style counterexample.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StepViolation {
    /// What kind of rule or safety property was broken.
    pub kind: StepViolationKind,
    /// A human-readable description of the state or step that broke the rule.
    pub detail: String,
    /// A `Story`-style counterexample snippet showing the clock, starting
    /// state, and step that produced this violation.
    pub story: String,
}

impl StepViolation {
    /// What kind of rule or safety property was broken.
    #[must_use]
    pub fn kind(&self) -> &StepViolationKind {
        &self.kind
    }

    /// The named rule that was broken, when the violation is an invariant or transition.
    #[must_use]
    pub fn rule(&self) -> Option<&RuleId> {
        match &self.kind {
            StepViolationKind::Invariant(rule)
            | StepViolationKind::Transition(rule)
            | StepViolationKind::DecisionTransition(rule) => Some(rule),
            StepViolationKind::Unsealed { .. }
            | StepViolationKind::LossyCompaction { .. }
            | StepViolationKind::Panicked { .. } => None,
        }
    }

    /// A human-readable description of the state or step that broke the rule.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// A `Story`-style counterexample snippet showing the clock, starting
    /// state, and step that produced this violation.
    #[must_use]
    pub fn story(&self) -> &str {
        &self.story
    }

    /// Whether this violation was caused by a panic (for example, an arithmetic
    /// overflow or failed assertion) caught by a `*_catching` checker.
    #[must_use]
    pub fn is_panic(&self) -> bool {
        matches!(self.kind, StepViolationKind::Panicked { .. })
    }
}

impl fmt::Display for StepViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}\n{}", self.kind, self.detail, self.story)
    }
}

impl Error for StepViolation {}

fn format_story<S: Message, C: Message>(
    now: Timestamp,
    state: &S,
    command: &C,
    outcome: &str,
) -> String {
    format!(
        "Story::new()\n    .clock(\"{now}\")\n    // from {}\n    .when({})\n    // {outcome}",
        code(state),
        code(command),
    )
}

/// Check every invariant of `A` against `state`.
///
/// Useful for validating an initial state or filtering arbitrary states in a
/// property test, fuzzer, or Kani harness before calling
/// [`check_aggregate_step`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns the first [`InvariantViolation`] whose invariant returns `false`.
pub fn check_invariants<A: Aggregate>(state: &A::State) -> Result<(), InvariantViolation> {
    for rule in A::invariants() {
        if !(rule.holds)(state) {
            return Err(InvariantViolation {
                rule: RuleId::new(A::NAME, rule.name),
                detail: format!("state {} breaks invariant", code(state)),
            });
        }
    }
    Ok(())
}

/// Run one command against an aggregate state and check all of `A`'s
/// invariants and transitions.
///
/// - If `decide` rejects the command, returns `Ok(None)`.
/// - If `decide` accepts the command, verifies that no event holds an unsealed
///   [`Sealed`](crate::vault::Sealed) value, folds `A::evolve` with stamped
///   [`Envelope`]s, checks every invariant in `A::invariants()` on the resulting
///   state, and (when at least one event was recorded) checks every transition
///   in `A::transitions()`. Returns `Ok(Some(after))` when all rules hold.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::decision::DecisionStates;
/// use alchemy_domain_test::model::Services;
/// use alchemy_domain_test::prelude::*;
/// use alchemy_domain_test::verify::{
///     InvariantViolation, StepViolation, StepViolationKind, check_aggregate_step,
///     check_aggregate_step_catching, check_compaction_step, check_compaction_step_catching,
///     check_decision_invariants, check_decision_step, check_decision_step_catching,
///     check_invariants, check_rewrite_step, check_rewrite_step_catching,
/// };
/// use bank_domain::{
///     Account, AccountEvent, AccountState, BringForward, Cents, CurrentActor, DepositMoney,
///     ForgetOwner, OpenAccount, RegisterCustomer, Registration,
/// };
///
/// let now = Timestamp::from_millis(0);
/// let services = Services::default().with(CurrentActor::Customer("sam".into()));
/// let cx = Cx::new(now, "cmd-1", &services)
///     .declaring::<CurrentActor>()
///     .expect("actor provided");
///
/// let unopened = AccountState::default();
/// let _: Result<(), InvariantViolation> = check_invariants::<Account>(&unopened);
/// let opened = check_aggregate_step::<Account, _>(
///     &unopened,
///     &OpenAccount {
///         account_id: "a-1".into(),
///         owner: "sam".into(),
///         tax_id: Redacted::new("tax-sam".into()),
///     },
///     &cx,
/// )
/// .expect("open preserves invariants")
/// .expect("open accepted");
///
/// let after: Result<Option<AccountState>, StepViolation> = check_aggregate_step_catching::<Account, _>(
///     &opened,
///     &DepositMoney { account_id: "a-1".into(), amount: Cents::new(500) },
///     &cx,
/// );
/// let _: Option<&StepViolationKind> = after.as_ref().err().map(StepViolation::kind);
/// let after = after.expect("deposit preserves invariants").expect("deposit accepted");
/// assert!(matches!(after, AccountState::Open(ref open) if open.balance == 500));
///
/// let reg_states: DecisionStates<Registration> = Default::default();
/// check_decision_invariants::<Registration>(&reg_states).expect("valid");
/// let reg_cmd = RegisterCustomer {
///     customer_id: "sam".into(),
///     name: "sam".into(),
///     username: "sam".into(),
///     tax_id: Redacted::new("tax-sam".into()),
/// };
/// check_decision_step::<Registration>(&reg_states, &reg_cmd, &cx).expect("valid");
/// check_decision_step_catching::<Registration>(&reg_states, &reg_cmd, &cx).expect("valid");
///
/// let history = vec![AccountEvent::AccountOpened {
///     customer_id: "sam".into(),
///     owner: "sam".into(),
///     tax_id: Redacted::new("tax-sam".into()),
/// }];
/// let rewrite = ForgetOwner { customer_id: "sam".into() };
/// check_rewrite_step(&rewrite, "a-1", &history, now).expect("valid");
/// check_rewrite_step_catching(&rewrite, "a-1", &history, now).expect("valid");
///
/// check_compaction_step::<BringForward>(&after, "a-1", 2, now).expect("lossless");
/// check_compaction_step_catching::<BringForward>(&after, "a-1", 2, now).expect("lossless");
/// ```
///
/// # Errors
/// Returns a [`StepViolation`] for the first unsealed event, broken invariant,
/// or broken transition, complete with a [`Story`](StepViolation::story)
/// counterexample snippet.
pub fn check_aggregate_step<A, C>(
    state: &A::State,
    command: &C,
    cx: &Cx<'_, C::Context>,
) -> Result<Option<A::State>, StepViolation>
where
    A: Aggregate + Handles<C>,
    C: Command,
{
    let Ok(events) = A::decide(state, command, cx) else {
        return Ok(None);
    };
    for event in &events {
        if let Some(subject) = event.unsealed() {
            let tag = event.tag().to_string();
            let outcome = format!("unsealed event {tag} for {subject}");
            return Err(StepViolation {
                kind: StepViolationKind::Unsealed {
                    block: Name::of_static(A::NAME),
                    event: tag.clone(),
                    subject: subject.to_string(),
                },
                detail: format!("event {tag} holds a value for {subject} that was never sealed"),
                story: format_story(cx.now(), state, command, &outcome),
            });
        }
    }
    let id = A::target(command);
    let stream = format!("{}/{id}", A::NAME);
    let base = cx.version().unwrap_or(0);
    let mut after = state.clone();
    for (index, event) in events.iter().enumerate() {
        let seq = base.saturating_add(u64::try_from(index).unwrap_or(u64::MAX)).saturating_add(1);
        let envelope = Envelope::new(&id, &stream, seq, cx.now(), cx.command_id(), cx.command_id());
        after = A::evolve(after, event, &envelope);
    }
    if let Err(violation) = check_invariants::<A>(&after) {
        let outcome = format!("-> {}", code(&after));
        return Err(violation.into_step(format_story(cx.now(), state, command, &outcome)));
    }
    if !events.is_empty() {
        let taken = Taken { command, events: &events, services: cx.services };
        let step = Step::new(state, &after, &taken);
        for rule in A::transitions() {
            if !(rule.holds)(&step) {
                let outcome = format!("-> {}", code(&after));
                return Err(StepViolation {
                    kind: StepViolationKind::Transition(RuleId::new(A::NAME, rule.name)),
                    detail: format!(
                        "{} went from {} to {}",
                        code(command),
                        code(state),
                        code(&after)
                    ),
                    story: format_story(cx.now(), state, command, &outcome),
                });
            }
        }
    }
    Ok(Some(after))
}

/// Like [`check_aggregate_step`], but also catches panics (such as integer
/// overflow or failed assertions inside `decide`, `evolve`, `invariants`, or
/// `transitions`) and returns them as a [`StepViolation`] with
/// [`StepViolationKind::Panicked`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// Under `panic = "abort"`, panics cannot be caught and abort the process as
/// usual.
///
/// # Errors
/// Returns a [`StepViolation`] for any unsealed event, broken invariant, broken
/// transition, or caught panic.
pub fn check_aggregate_step_catching<A, C>(
    state: &A::State,
    command: &C,
    cx: &Cx<'_, C::Context>,
) -> Result<Option<A::State>, StepViolation>
where
    A: Aggregate + Handles<C>,
    C: Command,
{
    match catch_unwind(AssertUnwindSafe(|| check_aggregate_step::<A, C>(state, command, cx))) {
        Ok(result) => result,
        Err(payload) => {
            let msg = panic_message(&*payload);
            let outcome = format!("panicked: {msg}");
            Err(StepViolation {
                kind: StepViolationKind::Panicked { block: Name::of_static(A::NAME) },
                detail: format!("{} panicked: {msg}", code(command)),
                story: format_story(cx.now(), state, command, &outcome),
            })
        }
    }
}

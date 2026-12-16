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

use super::{RuleId, RuleKind};
use crate::aggregate::{Step, Taken};
use crate::message::value::code;
use crate::{Aggregate, Command, Cx, Envelope, Handles, Message, Timestamp};
use std::any::Any;
use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A rule broken during a single-step check.
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepViolation {
    rule: RuleId,
    kind: RuleKind,
    detail: String,
    story: Option<String>,
}

impl StepViolation {
    pub(crate) fn new(rule: RuleId, kind: RuleKind, detail: String, story: Option<String>) -> Self {
        Self { rule, kind, detail, story }
    }

    pub(crate) fn with_story(mut self, story: String) -> Self {
        self.story = Some(story);
        self
    }

    /// The rule that was broken.
    #[must_use]
    pub fn rule(&self) -> &RuleId {
        &self.rule
    }

    /// What kind of rule was broken (an invariant, a transition, an unsealed
    /// event, or a panic caught by [`check_aggregate_step_catching`]).
    #[must_use]
    pub fn kind(&self) -> RuleKind {
        self.kind
    }

    /// A human-readable description of the state or step that broke the rule.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// A `Story`-style counterexample snippet showing the clock, starting
    /// state, and command that produced this violation, when available.
    #[must_use]
    pub fn story(&self) -> Option<&str> {
        self.story.as_deref()
    }

    /// Whether this violation was caused by a panic (for example, an arithmetic
    /// overflow or failed assertion) caught by [`check_aggregate_step_catching`].
    #[must_use]
    pub fn is_panic(&self) -> bool {
        self.kind == RuleKind::NeverDies
    }
}

impl fmt::Display for StepViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.detail)?;
        if let Some(story) = &self.story {
            write!(f, "\n{story}")?;
        }
        Ok(())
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

pub(super) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panicked".to_owned()
    }
}

/// Check every invariant of `A` against `state`.
///
/// Useful for validating an initial state or filtering arbitrary states in a
/// property test, fuzzer, or Kani harness before calling
/// [`check_aggregate_step`].
/// See [`check_aggregate_step#examples`](crate::verify::check_aggregate_step#examples).
///
/// # Errors
/// Returns the first [`StepViolation`] whose invariant returns `false`.
pub fn check_invariants<A: Aggregate>(state: &A::State) -> Result<(), StepViolation> {
    for rule in A::invariants() {
        if !(rule.holds)(state) {
            return Err(StepViolation {
                rule: RuleId::new(A::NAME, rule.name),
                kind: RuleKind::Invariant,
                detail: format!("state {} breaks invariant", code(state)),
                story: None,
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
///     StepViolation, check_aggregate_step, check_aggregate_step_catching, check_compaction_step,
///     check_compaction_step_catching, check_decision_invariants, check_decision_step,
///     check_decision_step_catching, check_invariants, check_rewrite_step,
///     check_rewrite_step_catching,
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
/// let _: Result<(), StepViolation> = check_invariants::<Account>(&unopened);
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
/// let after = check_aggregate_step_catching::<Account, _>(
///     &opened,
///     &DepositMoney { account_id: "a-1".into(), amount: Cents::new(500) },
///     &cx,
/// )
/// .expect("deposit preserves invariants")
/// .expect("deposit accepted");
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
            let outcome = format!("unsealed event {} for {subject}", event.tag());
            return Err(StepViolation {
                rule: RuleId::new(A::NAME, "Unsealed"),
                kind: RuleKind::Settles,
                detail: format!(
                    "event {} holds a value for {subject} that was never sealed",
                    event.tag()
                ),
                story: Some(format_story(cx.now(), state, command, &outcome)),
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
    if let Err(mut violation) = check_invariants::<A>(&after) {
        let outcome = format!("-> {}", code(&after));
        violation.story = Some(format_story(cx.now(), state, command, &outcome));
        return Err(violation);
    }
    if !events.is_empty() {
        let taken = Taken { command, events: &events, services: cx.services };
        let step = Step::new(state, &after, &taken);
        for rule in A::transitions() {
            if !(rule.holds)(&step) {
                let outcome = format!("-> {}", code(&after));
                return Err(StepViolation {
                    rule: RuleId::new(A::NAME, rule.name),
                    kind: RuleKind::Transition,
                    detail: format!(
                        "{} went from {} to {}",
                        code(command),
                        code(state),
                        code(&after)
                    ),
                    story: Some(format_story(cx.now(), state, command, &outcome)),
                });
            }
        }
    }
    Ok(Some(after))
}

/// Like [`check_aggregate_step`], but also catches panics (such as integer
/// overflow or failed assertions inside `decide`, `evolve`, `invariants`, or
/// `transitions`) and returns them as a [`StepViolation`] with
/// [`RuleKind::NeverDies`].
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
                rule: RuleId::new(A::NAME, "NeverDies"),
                kind: RuleKind::NeverDies,
                detail: format!("{} panicked: {msg}", code(command)),
                story: Some(format_story(cx.now(), state, command, &outcome)),
            })
        }
    }
}

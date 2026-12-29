//! Verifies a model's rules: runs every sequence of a few commands, with
//! every answer an external system may give, then longer random walks, and
//! looks for one that breaks a rule.
//!
//! A story checks one example. A rule says what is always true: an
//! aggregate's `invariants` and `transitions`, and a model's `invariant`,
//! `relation`, `eventually` and `sometimes`. The search looks for every rule:
//! a failure prints each rule broken with the shortest sequence found that
//! breaks it, as the steps of a story, which paste into a
//! [`#[story]`](macro@crate::story) and run (see [`ScriptStep`](crate::story::ScriptStep)).
//!
//! For property-based shrinking over generated command traces and inductive
//! single-step checks across all commands in `Aggregate::Commands`, enable the
//! optional `proptest` or `bolero` features (see `proptest` and `bolero`).
//! Pure single-step helpers ([`check_invariants`], [`check_aggregate_step`],
//! [`check_aggregate_step_catching`]) are always available with zero extra
//! dependencies and can be driven from unit tests, `proptest`, `bolero`, or
//! formal verification with Kani (`#[cfg(kani)]`).
//!
//! The model's code panicking in a sequence (an overflow, say) breaks "the
//! model's code never dies", with that sequence as the story. The search
//! catches the panic around the one sequence, on a runtime of its own, and
//! stops; under `panic = "abort"` there is nothing to catch, and the panic
//! aborts the process, as it does a story.
//!
//! # Examples
//!
//! A check a deposit breaks, and the report of the shortest sequence that
//! breaks it:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::story::{AsProvided, Probe, Violation};
//! # use bank_domain::*;
//! use alchemy_domain_test::story::{Probing, ScriptStep};
//! use alchemy_domain_test::verify::{
//!     Breach, BuiltinRule, Found, HoldOutcome, NamedRuleKind, NotVerified, Report, Rule, RuleId,
//!     RuleKind, RuleSubject, Sequence, Standing,
//! };
//!
//! #[story]
//! async fn at_most_forty(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
//!     let total = probe.query(AccountTotal, ForAccount { account: "a-1" }).await?;
//!     if total.total > 40 {
//!         return Err(Violation::new(format!("the total is {:?}", total.total)));
//!     }
//!     Ok(())
//! }
//!
//! #[story]
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let failed: NotVerified = Verify::driver(&InMemory::new(bank()?))
//!         .provide(CurrentActor::Customer("sam"))
//!         .commands([
//!             act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
//!             act(DepositMoney { account_id: "a-1", amount: 50 }),
//!         ])
//!         .invariant("AtMostForty", at_most_forty)
//!         .depth(3)
//!         .run()
//!         .expect_err("a deposit of 50 breaks it");
//!
//!     let report: &Report = failed.report();
//!     assert!(report.rules().iter().any(|rule| matches!(
//!         rule,
//!         Rule::Hold { subject: RuleSubject::Builtin(BuiltinRule::SystemNeverDies), .. }
//!     )));
//!     let rule: &Rule = (report.rules().iter())
//!         .find(|rule| rule.standing() == Standing::Broken)
//!         .expect("the rule broken");
//!     let Rule::Hold {
//!         subject: RuleSubject::Named { id, kind: NamedRuleKind::Invariant },
//!         outcome: HoldOutcome::Broken { breach, .. },
//!     } = rule
//!     else {
//!         unreachable!("an invariant broke");
//!     };
//!     let (id, breach): (&RuleId, &Breach) = (id, breach);
//!     assert_eq!((rule.kind(), id.to_string()), (RuleKind::Invariant, "AtMostForty".to_string()));
//!     assert_eq!((breach.found(), breach.commands()), (Found::Searched, 2));
//!     // The steps of a story that does it again, ending with the check that fails.
//!     let Sequence::Driver { steps, .. } = breach.sequence() else { unreachable!("a driver's") };
//!     let Some(ScriptStep::Holds { name, probing }) = steps.last() else { unreachable!("a check") };
//!     assert_eq!((name.as_str(), *probing), ("AtMostForty", Probing::AsProvided));
//!     println!("{}", breach.sequence());
//!     Ok(())
//! }
//! ```

#[cfg(feature = "bolero")]
#[cfg_attr(docsrs, doc(cfg(feature = "bolero")))]
pub mod bolero;
pub(crate) mod builder;
mod contexts;
mod driver;
#[cfg(kani)]
#[path = "kani_support.rs"]
pub mod kani;
mod lock;
#[cfg(feature = "proptest")]
#[cfg_attr(docsrs, doc(cfg(feature = "proptest")))]
pub mod proptest;
mod report;
mod rule_id;
mod rules;
mod run;
pub(crate) mod search;
mod step;
#[cfg(test)]
mod tests;
mod trace;

pub use builder::{Action, Injected, OfModel};
pub use driver::{NoReference, OfDriver, WithReference};
pub use lock::LockMode;
pub use report::{
    Answered, Breach, BuiltinRule, HoldOutcome, NamedRuleKind, NotVerified, RepeatedCall, Report,
    Rule, RuleKind, RuleSubject, Sequence, Standing,
};
pub use rule_id::RuleId;
pub use search::Found;
pub(crate) use search::unwinding;
pub use step::{
    InvariantViolation, StepViolation, StepViolationKind, check_aggregate_step,
    check_aggregate_step_catching, check_compaction_step, check_compaction_step_catching,
    check_decision_invariants, check_decision_step, check_decision_step_catching, check_invariants,
    check_rewrite_step, check_rewrite_step_catching,
};

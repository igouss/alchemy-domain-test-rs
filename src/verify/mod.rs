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
//! An aggregate's invariants and transitions are `Proved` when a prover
//! given with `Verify::prove` (feature `prove`) proves them for every command, from every
//! state the invariants allow, and every command leaves a state its type
//! allows; the others are `Checked` in the sequences run. Without a prover
//! nothing is proved.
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
//! use alchemy_domain_test::verify::{Breach, Found, NotVerified, Report, Rule, RuleId, RuleKind};
//! use alchemy_domain_test::verify::{Sequence, Standing};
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
//!     let rule: &Rule = (report.rules().iter())
//!         .find(|rule| rule.standing() == Standing::Broken)
//!         .expect("the rule broken");
//!     let id: &RuleId = rule.id().expect("an invariant's name");
//!     assert_eq!((rule.kind(), id.to_string()), (RuleKind::Invariant, "AtMostForty".to_string()));
//!     let breach: &Breach = rule.breach().expect("its breach");
//!     assert_eq!((breach.found(), breach.commands()), (Found::Searched, 2));
//!     // The steps of a story that does it again, ending with the check that fails.
//!     let Sequence::Driver(steps) = breach.sequence() else { unreachable!("a driver's") };
//!     let Some(ScriptStep::Holds { name, probing }) = steps.last() else { unreachable!("a check") };
//!     assert_eq!((name.as_str(), *probing), ("AtMostForty", Probing::AsProvided));
//!     println!("{}", breach.sequence());
//!     Ok(())
//! }
//! ```

pub(crate) mod builder;
mod contexts;
mod driver;
mod lock;
#[cfg(feature = "prove")]
pub(crate) mod proving;
#[cfg(not(feature = "prove"))]
#[path = "without_prover.rs"]
mod proving;
mod report;
mod rule_id;
mod rules;
mod run;
pub(crate) mod search;
#[cfg(test)]
mod tests;
mod trace;

pub use builder::{Action, Injected, OfModel};
pub use driver::OfDriver;
pub use lock::LockMode;
#[cfg(feature = "prove")]
pub use proving::Deaths;
pub use report::{
    Answered, Breach, NotVerified, RepeatedCall, Report, Rule, RuleKind, Sequence, Standing,
    Unproved,
};
pub use rule_id::RuleId;
pub use search::Found;

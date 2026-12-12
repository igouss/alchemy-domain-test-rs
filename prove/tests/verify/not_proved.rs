//! What keeps a rule from being proved, and says so: a decision that reads
//! the aggregate, the command that breaks it, and a command never accepted;
//! and a request context a command declares, which `Verify` needs a value of.

use super::{Deposit, Ledger, LedgerEvent, LedgerState, Withdraw, rule, rule_standing};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::model::DefinitionError;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Verdict;
use alchemy_domain_test::verify::prover::{Gap, Unproved};
use alchemy_domain_test::verify::{RuleId, Standing};

ledger!(Labels, Label);

ledger!(Repairs, Repair);

/// Formats the amount: not followed by the prover.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Label {
    pub(crate) amount: Int,
}

impl Handles<Label> for Labels {
    fn target(_: &Label) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, c: &Label, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if format!("{}", c.amount).len() > 3 {
            return Err("too long");
        }
        Ok(vec![LedgerEvent::Moved { balance: s.balance }])
    }
    fn reply(_: &LedgerState, _: &Label) {}
}

/// Only acts on a negative balance, which `NonNegative` rules out: never accepted.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Repair;

impl Handles<Repair> for Repairs {
    fn target(_: &Repair) -> String {
        "one".to_string()
    }
    fn decide(s: &LedgerState, _: &Repair, _: &Cx<'_>) -> Result<Vec<LedgerEvent>, &'static str> {
        if s.balance < 0 {
            Ok(vec![LedgerEvent::Moved { balance: Int::ZERO }])
        } else {
            Err("nothing to repair")
        }
    }
    fn reply(_: &LedgerState, _: &Repair) {}
}

fn alone<A: Aggregate>(aggregate: A) -> Result<InMemory, DefinitionError> {
    Model::builder("Bank").aggregate(aggregate).build().map(InMemory::new)
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Rebalance {
    pub(crate) from: String,
    pub(crate) to: String,
}

/// Reads two ledgers, and records nothing: hosting it is enough.
pub(crate) struct Rebalancing;

impl Decision for Rebalancing {
    type Command = Rebalance;
    type Reads =
        (alchemy_domain_test::decision::Slot<Ledger>, alchemy_domain_test::decision::Slot<Ledger>);
    fn reads(cmd: &Rebalance) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(_: &mut Self::Reads, _: &Rebalance, _: &Cx<'_>) -> Result<(), &'static str> {
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Rebalance) {}
}

#[test]
#[story]
fn a_decision_that_reads_the_aggregate_keeps_a_rule_checked() {
    // No sequence sends its command: a decision the model hosts may record on
    // what it reads, and a decision is not proved.
    let in_memory = InMemory::new(
        Model::builder("Bank").aggregate(Ledger).decision(Rebalancing).build().unwrap(),
    );
    let report = Verify::new(&in_memory)
        .commands([act(Deposit { amount: 50 }), act(Withdraw { amount: 30 })])
        .walks(5, 6)
        .prove(Prove::new(Ledger))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing, Standing::Checked, "{report}");
    assert!(
        matches!(
            &rule.unproved,
            Some(Unproved::NotCovered(Gap::Decision {
                aggregate: "Ledger",
                decision
            })) if decision == "Rebalance"
        ),
        "{report}"
    );
    assert_eq!(
        report.to_string(),
        "  ✓ Ledger.NonNegative (invariant): checked, looked at 33 times\n      not proved: the decision Rebalance reads Ledger and may record on it, and a decision is not proved\n  11 sequences run"
    );
}

/// Who pays in: a request context `Pay` declares.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub(crate) struct Teller {
    pub(crate) name: Str,
}

impl RequestContext for Teller {}

ledger!(Tills, Pay);

/// Paid in at a till, by a teller: it declares who sends it.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(context = Teller, rejection = &'static str)]
pub(crate) struct Pay;

impl Handles<Pay> for Tills {
    fn target(_: &Pay) -> String {
        "one".to_string()
    }
    fn decide(
        s: &LedgerState,
        _: &Pay,
        _: &Cx<'_, Teller>,
    ) -> Result<Vec<LedgerEvent>, &'static str> {
        Ok(vec![LedgerEvent::Moved { balance: s.balance }])
    }
    fn reply(_: &LedgerState, _: &Pay) {}
}

/// The proof and `Verify` read the same declaration: the proof sends `Pay`
/// with any teller, and `Verify` needs one to send it with.
#[test]
#[story]
fn a_context_a_command_declares_needs_a_value_to_verify_with() {
    let tills = || {
        Verify::new(&alone(Tills).unwrap())
            .commands([act(Pay)])
            .walks(5, 6)
            .prove(Prove::new(Tills))
    };
    let not = tills().run().expect_err("no teller is given");
    assert_eq!(
        not.message,
        [
            "Pay needs the request context Teller: give Verify a value of it with .provide(..)",
            "",
            "  ✓ Tills.NonNegative (invariant): proved, looked at 0 times",
            "  0 sequences run",
        ]
        .join("\n")
    );
    let report =
        tills().provide(Teller { name: "ann" }).run().unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(rule_standing(&report, &RuleId::new("Tills", "NonNegative")), Standing::Proved);
}

#[test]
#[story]
fn why_a_rule_is_not_proved_names_the_command() {
    let report = Verify::new(&alone(Labels).unwrap())
        .commands([act(Label { amount: 7 })])
        .walks(5, 6)
        .prove(Prove::new(Labels))
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Labels", "NonNegative"));
    assert_eq!(rule.standing, Standing::Checked);
    let Some(Unproved::Verdict { command, verdict: Verdict::NotTranslated { at, reason } }) =
        &rule.unproved
    else {
        panic!("{report}")
    };
    assert_eq!(*command, "Label");
    assert_eq!(reason, "a symbolic Int formatted ({:?} or {})");
    // Formatting passes on no caller: the report names the command, not a line.
    assert_eq!(*at, None);
    let shown = report.to_string();
    assert_eq!(
        shown,
        "  ✓ Labels.NonNegative (invariant): checked, looked at 33 times\n      not proved for Label: not supported: a symbolic Int formatted ({:?} or {})\n  7 sequences run"
    );
}

#[test]
fn a_command_never_accepted_fails_the_verification() {
    let not = Verify::new(&alone(Repairs).unwrap())
        .commands([act(Repair)])
        .walks(5, 6)
        .prove(Prove::new(Repairs))
        .run()
        .expect_err("Repair is never accepted");
    assert_eq!(
        not.message,
        [
            "Repairs.Repair is never accepted: no state the invariants allow lets it record an event",
            "",
            "  ✓ Repairs.NonNegative (invariant): proved, looked at 0 times",
            "  7 sequences run",
        ]
        .join("\n")
    );
}

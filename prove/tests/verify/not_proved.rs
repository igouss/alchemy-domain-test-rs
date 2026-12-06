//! What keeps a rule from being proved, and says so: a decision that reads
//! the aggregate, a service the proof does not vary, the command that breaks
//! it, and a command never accepted.

use super::{Deposit, Ledger, LedgerEvent, LedgerState, Withdraw, moves, rule, rule_standing};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Verdict;
use alchemy_domain_test::verify::prover::{Gap, Unproved};
use alchemy_domain_test::verify::{RuleId, Standing};

ledger!(Labels, Label);

ledger!(Repairs, Repair);

/// Formats the amount: not followed by the prover.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Label {
    pub amount: Int,
}

command!(Label);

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
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Repair;

command!(Repair);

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

fn alone<A: Aggregate>() -> Story {
    Story::new(Model::builder("Bank").aggregate::<A>().build().unwrap())
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Rebalance {
    pub from: String,
    pub to: String,
}

impl Command for Rebalance {
    const NAME: &'static str = "Rebalance";
    type Rejection = &'static str;
    type Reply = ();
}

/// Reads two ledgers, and records nothing: hosting it is enough.
pub struct Rebalancing;

impl Decision for Rebalancing {
    const NAME: &'static str = "Rebalance";
    type Command = Rebalance;
    type Reads = (
        alchemy_domain_test::decision::Slot<Ledger>,
        alchemy_domain_test::decision::Slot<Ledger>,
    );
    fn reads(cmd: &Rebalance) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())
    }
    fn decide(_: &mut Self::Reads, _: &Rebalance, _: &Cx<'_>) -> Result<(), &'static str> {
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &Rebalance) {}
}

#[test]
fn a_decision_that_reads_the_aggregate_keeps_a_rule_checked() {
    // No sequence sends its command: a decision the model hosts may record on
    // what it reads, and a decision is not proved.
    let story = Story::new(
        Model::builder("Bank")
            .aggregate::<Ledger>()
            .decision::<Rebalancing>()
            .build()
            .unwrap(),
    );
    let report = Verify::new(&story)
        .commands([
            act(Deposit { amount: 50.into() }),
            act(Withdraw { amount: 30.into() }),
        ])
        .walks(5, 6)
        .prove(Prove::<Ledger>::new())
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

/// Who sends a command: a request context.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Teller {
    pub name: Str,
}

#[test]
fn a_service_the_proof_does_not_vary_keeps_a_rule_checked() {
    let report = moves()
        .provide(Teller { name: "ann".into() })
        .prove(Prove::<Ledger>::new())
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Ledger", "NonNegative"));
    assert_eq!(rule.standing, Standing::Checked);
    assert!(matches!(
        &rule.unproved,
        Some(Unproved::NotCovered(Gap::Service { service: "Teller" }))
    ));
    assert_eq!(
        report.to_string(),
        "  ✓ Ledger.NonNegative (invariant): checked, looked at 21 times\n      not proved: Verify provides Teller, which the proof takes as absent: add .context::<Teller>()\n  17 sequences run"
    );
    // Declared, it is varied, and the rule is proved.
    let report = moves()
        .provide(Teller { name: "ann".into() })
        .prove(Prove::<Ledger>::new().context::<Teller>())
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    assert_eq!(
        rule_standing(&report, &RuleId::new("Ledger", "NonNegative")),
        Standing::Proved
    );
}

#[test]
fn why_a_rule_is_not_proved_names_the_command() {
    let report = Verify::new(&alone::<Labels>())
        .commands([act(Label { amount: 7.into() })])
        .walks(5, 6)
        .prove(Prove::<Labels>::new())
        .run()
        .unwrap_or_else(|not| panic!("{not}"));
    let rule = rule(&report, &RuleId::new("Labels", "NonNegative"));
    assert_eq!(rule.standing, Standing::Checked);
    let Some(Unproved::Verdict {
        command,
        verdict: Verdict::NotTranslated { at, reason },
    }) = &rule.unproved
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
    let not = Verify::new(&alone::<Repairs>())
        .commands([act(Repair)])
        .walks(5, 6)
        .prove(Prove::<Repairs>::new())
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

//! A state's range is assumed of every state a proof starts from: the
//! initial state has to be one, or nothing is proved from it.

use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Unproved;
use alchemy_domain_test::verify::{RuleId, Standing};

/// A dial set from 1 to 5, which starts at 0: out of its range.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct DialState {
    #[symbolic(range = 1..=5)]
    pub level: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Turned {
    pub level: Int,
}

pub struct Dial;

impl Aggregate for Dial {
    const NAME: &'static str = "Dial";
    type State = DialState;
    type Event = Turned;
    type Commands = Turn;
    fn evolve(_: DialState, event: &Turned, _: &Envelope<'_>) -> DialState {
        DialState { level: event.level }
    }
    fn invariants() -> Vec<Invariant<DialState>> {
        vec![Invariant::new("AtMostFive", |dial| dial.level <= 5)]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Turn {
    pub id: Str,
    #[symbolic(range = 1..=5)]
    pub level: Int,
}
command!(Turn, Never);

impl Handles<Turn> for Dial {
    fn target(command: &Turn) -> String {
        command.id.to_string()
    }
    fn decide(_: &DialState, command: &Turn, _: &Cx<'_>) -> Result<Vec<Turned>, Never> {
        Ok(vec![Turned {
            level: command.level,
        }])
    }
    fn reply(_: &DialState, _: &Turn) {}
}

#[test]
fn an_initial_state_out_of_its_range_proves_nothing() {
    let proof = Prove::<Dial>::new().run();
    assert!(!proof.fits.initial, "{proof}");
    assert!(proof.fits.commands[0].verdict.is_proved(), "{proof}");
    assert!(
        (proof.to_string().lines()).any(|line| line == "    ✗ the initial state is not one"),
        "{proof}"
    );
    assert!(!proof.proved());
    let story = Story::new(Model::builder("Dials").aggregate::<Dial>().build().unwrap());
    let report = Verify::new(&story)
        .commands([act(Turn {
            id: "d-1".into(),
            level: 3.into(),
        })])
        .walks(0, 0)
        .prove(Prove::<Dial>::new())
        .run()
        .expect("no level is past five");
    let rule = &report.rules[0];
    assert_eq!(rule.id, RuleId::new("Dial", "AtMostFive"));
    assert_eq!(rule.standing, Standing::Checked);
    assert!(
        matches!(rule.unproved, Some(Unproved::StartsOutside)),
        "{report}"
    );
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Dial.AtMostFive (invariant): checked, looked at 3 times",
            "      not proved: proved only from a state its type allows, and the initial state is not one",
            "  2 sequences run",
        ]
        .join("\n")
    );
}

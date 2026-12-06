//! Mirrors the tests of `test/Guards.test.ts` about what a proof and a
//! search cover: a pass has to mean the whole check was done. Its other
//! tests are about reading TypeScript source, and have no counterpart (see
//! prove/docs/upstreams-verify-tests-classified.md).

use super::{commands, rule};
use alchemy_domain_prove::Prove;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::{Unproved, Verdict};
use alchemy_domain_test::verify::{RuleId, Standing};

// ------------------------------------------------------------ a state out of its range (test/fixtures/Gap.aggregate.ts)

/// `b` stays at or above zero only while `a` does, and the range says `a`
/// does. `Lower` takes `a` below zero, so the range's promise is false.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct GapState {
    #[symbolic(range = 0..=i64::MAX)]
    pub a: Int,
    pub b: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum GapEvent {
    Copied { b: Int },
    Lowered,
}

pub struct Gap;

impl Aggregate for Gap {
    const NAME: &'static str = "Gap";
    type State = GapState;
    type Event = GapEvent;
    type Commands = (Copy, Lower);
    fn evolve(gap: GapState, event: &GapEvent, _: &Envelope<'_>) -> GapState {
        match event {
            GapEvent::Copied { b } => GapState { b: *b, ..gap },
            GapEvent::Lowered => GapState {
                a: gap.a - 1,
                ..gap
            },
        }
    }
    fn invariants() -> Vec<Invariant<GapState>> {
        vec![Invariant::new("BNotNegative", |gap| gap.b >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Copy {
    pub id: Str,
}

impl Command for Copy {
    const NAME: &'static str = "Copy";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Copy> for Gap {
    fn target(command: &Copy) -> String {
        command.id.to_string()
    }
    fn decide(gap: &GapState, _: &Copy, _: &Cx<'_>) -> Result<Vec<GapEvent>, Never> {
        Ok(vec![GapEvent::Copied { b: gap.a }])
    }
    fn reply(_: &GapState, _: &Copy) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Lower {
    pub id: Str,
}

impl Command for Lower {
    const NAME: &'static str = "Lower";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Lower> for Gap {
    fn target(command: &Lower) -> String {
        command.id.to_string()
    }
    fn decide(_: &GapState, _: &Lower, _: &Cx<'_>) -> Result<Vec<GapEvent>, Never> {
        Ok(vec![GapEvent::Lowered])
    }
    fn reply(_: &GapState, _: &Lower) {}
}

fn gaps() -> Story {
    Story::new(Model::builder("Gaps").aggregate::<Gap>().build().unwrap())
}

/// Mirrors "a command that takes the state out of its schema is not proved".
#[test]
fn a_command_that_takes_the_state_out_of_its_range_is_not_proved() {
    let proof = Prove::<Gap>::new().run();
    let fits: Vec<_> = (proof.fits.commands.iter())
        .map(|row| (row.command, row.verdict.label()))
        .collect();
    assert_eq!(fits, [("Copy", "proved"), ("Lower", "violated")], "{proof}");
    let Verdict::Violated(found) = &proof.fits.commands[1].verdict else {
        panic!("{proof}")
    };
    // Upstream's solver leaves { a: -1, b: 0 }; z3 here picks b = 37.
    assert_eq!(found.after, "GapState { a: -1, b: 37 }");
    // No command breaks the invariant from a state in the range, and still it is not proved.
    let rule_rows: Vec<_> = (proof
        .rule("BNotNegative")
        .expect("the invariant")
        .commands
        .iter())
    .map(|row| row.verdict.label())
    .collect();
    assert_eq!(rule_rows, ["proved", "proved"]);
    assert!(!proof.proved(), "{proof}");
    // The sequence the proof would have missed is the one the search finds.
    let not = Verify::new(&gaps())
        .commands([
            act(Copy { id: "g-1".into() }),
            act(Lower { id: "g-1".into() }),
        ])
        .walks(0, 0)
        .prove(Prove::<Gap>::new())
        .run()
        .expect_err("Lower then Copy makes b negative");
    let broken = rule(&not.report, &RuleId::new("Gap", "BNotNegative"));
    assert_eq!(broken.standing, Standing::Broken);
    assert_eq!(commands(broken), ["Lower", "Copy"]);
}

/// Mirrors "a command that takes the state out of its schema is not
/// proved", where no sequence breaks the rule: the proof that skips the
/// states `Lower` leaves is not taken for one.
#[test]
fn a_rule_only_proved_from_a_state_in_range_is_checked() {
    let report = Verify::new(&gaps())
        .commands([act(Copy { id: "g-1".into() })])
        .walks(0, 0)
        .prove(Prove::<Gap>::new())
        .run()
        .expect("Copy alone keeps b at zero");
    let checked = rule(&report, &RuleId::new("Gap", "BNotNegative"));
    assert_eq!(checked.standing, Standing::Checked, "{report}");
    assert!(
        matches!(
            checked.unproved,
            Some(Unproved::Leaves {
                command: "Lower",
                ..
            })
        ),
        "{report}"
    );
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Gap.BNotNegative (invariant): checked, looked at 10 times",
            "      not proved: proved only from a state its type allows, which Lower leaves: Lower { id: \"\" } takes GapState { a: 0, b: 37 } to GapState { a: -1, b: 37 }",
            "  6 sequences run",
        ]
        .join("\n")
    );
}

// ------------------------------------------------------------ a command never accepted (test/fixtures/Deny.aggregate.ts)

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct DenyState {
    pub n: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Went;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Denied;

/// Its only command is always rejected, so nothing ever happens to it.
pub struct Deny;

impl Aggregate for Deny {
    const NAME: &'static str = "Deny";
    type State = DenyState;
    type Event = Went;
    type Commands = Go;
    fn evolve(deny: DenyState, _: &Went, _: &Envelope<'_>) -> DenyState {
        DenyState { n: deny.n - 1 }
    }
    fn invariants() -> Vec<Invariant<DenyState>> {
        vec![Invariant::new("NotNegative", |deny| deny.n >= 0)]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Go {
    pub id: Str,
}

impl Command for Go {
    const NAME: &'static str = "Go";
    type Rejection = Denied;
    type Reply = ();
}

impl Handles<Go> for Deny {
    fn target(command: &Go) -> String {
        command.id.to_string()
    }
    fn decide(_: &DenyState, _: &Go, _: &Cx<'_>) -> Result<Vec<Went>, Denied> {
        Err(Denied)
    }
    fn reply(_: &DenyState, _: &Go) {}
}

/// Mirrors "a command that is never accepted proves nothing".
#[test]
fn a_command_that_is_never_accepted_proves_nothing() {
    let proof = Prove::<Deny>::new().run();
    let go = proof.command("Go").expect("the proof decides Go");
    assert_eq!(go.accepted, Some(false), "{proof}");
    assert!(!proof.proved());
    let story = Story::new(
        Model::builder("Denials")
            .aggregate::<Deny>()
            .build()
            .unwrap(),
    );
    let not = Verify::new(&story)
        .commands([act(Go { id: "d-1".into() })])
        .walks(0, 0)
        .prove(Prove::<Deny>::new())
        .run()
        .expect_err("Go is never accepted");
    // Without a proof the search fails too, as upstream's explorer does; it
    // says the rule is never looked at, where upstream's lists `Go` as dead.
    let searched = Verify::new(&story)
        .commands([act(Go { id: "d-1".into() })])
        .walks(0, 0)
        .run()
        .expect_err("nothing reaches Deny");
    assert_eq!(
        searched.message,
        [
            "Deny.NotNegative (invariant) was never looked at: no command given reaches its aggregate",
            "",
            "  ? Deny.NotNegative (invariant): unseen, looked at 0 times",
            "  2 sequences run",
        ]
        .join("\n")
    );
    assert_eq!(
        not.message,
        [
            "Deny.Go is never accepted: no state the invariants allow lets it record an event",
            "",
            "  ✓ Deny.NotNegative (invariant): proved, looked at 0 times",
            "  2 sequences run",
        ]
        .join("\n")
    );
}

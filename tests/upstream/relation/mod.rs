//! Mirrors `test/Relation.test.ts`: a relation is about a few instances,
//! one of each aggregate it names, and holds of every choice of them, no two
//! the same. Upstream proves a relation where every command and decision
//! that records on its aggregates keeps it; that proof is not ported, so
//! here a relation is checked, and says so.

mod club;

use super::standings;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::prover::Unproved;
use alchemy_domain_test::verify::{Report, Rule, RuleId, RuleKind, Standing};
use club::*;

fn rule<'a>(report: &'a Report, id: &RuleId) -> &'a Rule {
    (report.rules.iter())
        .find(|rule| rule.id == *id)
        .unwrap_or_else(|| panic!("no rule {id} in {report}"))
}

/// The commands of a rule's story, by name.
fn commands(rule: &Rule) -> Vec<&str> {
    (rule.story.iter().flatten())
        .filter_map(ScriptStep::command)
        .filter_map(|command| command.split([' ', '(']).next())
        .collect()
}

/// Mirrors "relations that each side's decisions keep are proved together".
/// Upstream proves both; here both are checked, and say why they are not proved.
#[test]
fn relations_each_sides_decisions_keep_are_checked() {
    let report = Verify::new(&Story::new(club()))
        .commands(joins_and_leaves())
        .walks(20, 12)
        .run()
        .expect("the club keeps its relations");
    let rule_id = |name| RuleId::new("Club", name);
    assert_eq!(
        standings(&report),
        [
            (
                rule_id("AMemberIsInTheirSeat"),
                RuleKind::Relation,
                Standing::Checked
            ),
            (
                rule_id("ATakenSeatHasItsMember"),
                RuleKind::Relation,
                Standing::Checked
            ),
        ]
    );
    for rule in &report.rules {
        assert!(
            matches!(rule.unproved, Some(Unproved::Relation)),
            "{report}"
        );
    }
    assert_eq!(
        report.to_string(),
        [
            "  ✓ Club.AMemberIsInTheirSeat (relation): checked, looked at 276 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  ✓ Club.ATakenSeatHasItsMember (relation): checked, looked at 276 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  40 sequences run",
        ]
        .join("\n")
    );
}

/// Mirrors "a relation too weak to prove itself is checked, and says what
/// the proof fails on": checked, and asking for it to be proved fails.
#[test]
fn a_relation_is_checked_and_asking_for_it_to_be_proved_fails() {
    let verify = || Verify::new(&Story::new(vague())).commands(joins_and_leaves());
    let report = verify().walks(20, 12).run().expect("the relation holds");
    let id = RuleId::new("Vague", "ASeatedMembersSeatIsTaken");
    assert_eq!(rule(&report, &id).standing, Standing::Checked);
    let not = verify()
        .walks(0, 0)
        .require_proved([id])
        .run()
        .expect_err("a relation is not proved");
    assert_eq!(
        not.message,
        [
            "Vague.ASeatedMembersSeatIsTaken is required to be proved, and is only checked",
            "",
            "  ✓ Vague.ASeatedMembersSeatIsTaken (relation): checked, looked at 36 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  20 sequences run",
        ]
        .join("\n")
    );
}

/// Mirrors "a relation one decision breaks fails with the commands that
/// break it": a member takes a seat, and the seat is cleared from under them.
#[test]
fn a_relation_one_decision_breaks_fails_with_the_commands_that_break_it() {
    let not = Verify::new(&Story::new(careless()))
        .commands([
            act(JoinClub {
                member: "m-1".into(),
                seat: "s-1".into(),
            }),
            act(ClearSeat { seat: "s-1".into() }),
        ])
        .walks(20, 12)
        .run()
        .expect_err("a seat is cleared from under its member");
    let broken = rule(
        &not.report,
        &RuleId::new("Careless", "AMemberIsInTheirSeat"),
    );
    assert_eq!(broken.standing, Standing::Broken);
    assert_eq!(commands(broken), ["JoinClub", "ClearSeat"]);
    assert_eq!(
        not.message,
        [
            "Careless.AMemberIsInTheirSeat (relation) is broken: it does not hold with nothing left to react",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(JoinClub { member: \"m-1\", seat: \"s-1\" })",
            "        .when(ClearSeat { seat: \"s-1\" })",
            "",
            "  ✗ Careless.AMemberIsInTheirSeat (relation): broken, looked at 250 times",
            "      not proved: a relation is only checked (the relation prover is not ported)",
            "  26 sequences run",
        ]
        .join("\n")
    );
}

// ------------------------------------------------------------ a park whose benches empty themselves

/// A seat that frees itself, with a command of its own.
pub struct Bench;

impl Aggregate for Bench {
    const NAME: &'static str = "Bench";
    type State = SeatState;
    type Event = SeatEvent;
    type Commands = Vacate;
    fn evolve(_: SeatState, event: &SeatEvent, _: &Envelope<'_>) -> SeatState {
        seat_evolve(event)
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Vacate {
    pub id: String,
}

impl Command for Vacate {
    const NAME: &'static str = "Vacate";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Vacate> for Bench {
    fn target(command: &Vacate) -> String {
        command.id.clone()
    }
    fn decide(bench: &SeatState, _: &Vacate, _: &Cx<'_>) -> Result<Vec<SeatEvent>, Never> {
        Ok(match bench {
            SeatState::Taken { .. } => vec![SeatEvent::SeatFreed],
            SeatState::Free => Vec::new(),
        })
    }
    fn reply(_: &SeatState, _: &Vacate) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct SitDown {
    pub member: String,
    pub bench: String,
}

impl Command for SitDown {
    const NAME: &'static str = "SitDown";
    type Rejection = NotFree;
    type Reply = ();
}

pub struct Sit;

impl Decision for Sit {
    const NAME: &'static str = "SitDown";
    type Command = SitDown;
    type Reads = (Slot<Member>, Slot<Bench>);
    fn reads(command: &SitDown) -> (String, String) {
        (command.member.clone(), command.bench.clone())
    }
    fn decide((member, bench): &mut Self::Reads, _: &SitDown, _: &Cx<'_>) -> Result<(), NotFree> {
        if *member.state() != MemberState::Out || *bench.state() != SeatState::Free {
            return Err(NotFree);
        }
        let (member_id, bench_id) = (member.id().to_string(), bench.id().to_string());
        member.record(MemberEvent::Joined { seat: bench_id });
        bench.record(SeatEvent::SeatTaken { member: member_id });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &SitDown) {}
}

/// Mirrors "an aggregate's own command that breaks a relation is named by
/// the proof and found by the search": the search part. (The proof's
/// `Bench.Vacate` is the relation prover, not ported.)
#[test]
fn an_aggregates_own_command_that_breaks_a_relation_is_found_by_the_search() {
    let park = Model::builder("Park")
        .aggregate::<Member>()
        .aggregate::<Bench>()
        .decision::<Sit>()
        .relation::<(Member, Bench)>("AMemberIsOnTheirBench", |(member, bench)| {
            a_member_is_in_their_seat(member.state, bench.id(), bench.state, member.id())
        })
        .build()
        .expect("the park is well defined");
    let not = Verify::new(&Story::new(park))
        .commands([
            act(SitDown {
                member: "m-1".into(),
                bench: "b-1".into(),
            }),
            act(Vacate { id: "b-1".into() }),
        ])
        .walks(20, 12)
        .run()
        .expect_err("a bench empties itself under its member");
    let broken = rule(&not.report, &RuleId::new("Park", "AMemberIsOnTheirBench"));
    assert_eq!(broken.standing, Standing::Broken);
    assert_eq!(commands(broken), ["SitDown", "Vacate"]);
    assert!(matches!(broken.unproved, Some(Unproved::Relation)), "{not}");
}

//! Code that reads the clock (`cx.now()`, `envelope.at()`) is proved for
//! every time; a rule broken at some times only is violated at a time its
//! printed story reproduces, and `Verify` sends the counterexample there.

use super::Tally;
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::Unproved;
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Int, Invariant, Message, Model,
    Story, Symbolic, Timestamp, Verify, act, rule, story,
};
use std::convert::Infallible;

/// 2026-01-01T00:00:00Z.
const NEW_YEAR: Timestamp = Timestamp::from_millis(1_767_225_600_000);

/// A tally stamped by the clock.
#[derive(Block)]
pub(crate) struct Stamped;

impl Aggregate for Stamped {
    type State = Tally;
    type Event = Int;
    type Commands = Stamp;
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

/// Records one once the year has turned, and nothing before.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Stamp {
    pub(crate) amount: Int,
}

impl Handles<Stamp> for Stamped {
    fn target(_: &Stamp) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Stamp, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![Int::new(i64::from(cx.now() >= NEW_YEAR))])
    }
    fn reply(_: &Tally, _: &Stamp) {}
}

/// Keeps what it records only once the year has turned.
#[derive(Block)]
pub(crate) struct Dated;

impl Aggregate for Dated {
    type State = Tally;
    type Event = Int;
    type Commands = (Note, Millis);
    fn evolve(state: Tally, seen: &Int, envelope: &Envelope<'_>) -> Tally {
        if envelope.at() >= NEW_YEAR { Tally { seen: *seen } } else { state }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Note {
    pub(crate) amount: Int,
}

impl Handles<Note> for Dated {
    fn target(_: &Note) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, command: &Note, _: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(if command.amount >= 0 { vec![command.amount] } else { Vec::new() })
    }
    fn reply(_: &Tally, _: &Note) {}
}

/// Reads the clock out as an `i64`.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Millis;

impl Handles<Millis> for Dated {
    fn target(_: &Millis) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Millis, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![Int::new(cx.now().millis() % 2)])
    }
    fn reply(_: &Tally, _: &Millis) {}
}

#[test]
fn a_rule_over_code_that_reads_the_clock_is_proved_for_every_time() {
    let decide = Prove::new(Stamped).run();
    assert!(
        decide.verdict("NonNegative", "Stamp").unwrap().is_proved(),
        "a decide that reads cx.now() is proved for every time\n{decide}"
    );
    assert_eq!(decide.command("Stamp").unwrap().accepted, Some(true));
    let evolve = Prove::new(Dated).run();
    assert!(
        evolve.verdict("NonNegative", "Note").unwrap().is_proved(),
        "an evolve that reads envelope.at() is proved for every time\n{evolve}"
    );
    assert_snapshot!(
        "a_rule_over_code_that_reads_the_clock_is_proved_for_every_time_assumptions",
        evolve.assumptions().join("\n")
    );
}

#[test]
fn the_clock_read_out_as_milliseconds_is_not_followed() {
    let proof = Prove::new(Dated).run();
    let Verdict::NotTranslated { at, reason } = proof.verdict("NonNegative", "Millis").unwrap()
    else {
        panic!("Timestamp::millis on the clock is not followed\n{proof}")
    };
    assert_eq!(reason, "a symbolic Timestamp read as milliseconds");
    assert!(at.as_ref().is_some_and(|site| site.file.ends_with("clock.rs")), "{proof}");
}

/// An offer accepted by its deadline: `Accept` checks the clock against the
/// deadline the command carries, and `evolve` keeps the commit time.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct Offer {
    pub(crate) accepted: Option<Timestamp>,
    pub(crate) deadline: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum OfferEvent {
    Accepted { deadline: Timestamp },
}

#[derive(Block)]
pub(crate) struct Offers;

impl Aggregate for Offers {
    type State = Offer;
    type Event = OfferEvent;
    type Commands = (Accept, AcceptLate);
    fn evolve(_: Offer, event: &OfferEvent, envelope: &Envelope<'_>) -> Offer {
        let OfferEvent::Accepted { deadline } = event;
        Offer { accepted: Some(envelope.at()), deadline: Some(*deadline) }
    }
    fn invariants() -> Vec<Invariant<Offer>> {
        vec![Invariant::new(
            "AcceptedInTime",
            rule!(|offer| match (offer.accepted, offer.deadline) {
                (Some(at), Some(by)) => at <= by,
                _ => true,
            }),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Accept {
    pub(crate) deadline: Timestamp,
}

impl Handles<Accept> for Offers {
    fn target(_: &Accept) -> String {
        "one".to_string()
    }
    fn decide(_: &Offer, command: &Accept, cx: &Cx<'_>) -> Result<Vec<OfferEvent>, &'static str> {
        if cx.now() > command.deadline {
            return Err("too late");
        }
        Ok(vec![OfferEvent::Accepted { deadline: command.deadline }])
    }
    fn reply(_: &Offer, _: &Accept) {}
}

/// Accepts whenever it is sent: past the deadline too.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct AcceptLate {
    pub(crate) deadline: Timestamp,
}

impl Handles<AcceptLate> for Offers {
    fn target(_: &AcceptLate) -> String {
        "one".to_string()
    }
    fn decide(_: &Offer, command: &AcceptLate, _: &Cx<'_>) -> Result<Vec<OfferEvent>, Infallible> {
        Ok(vec![OfferEvent::Accepted { deadline: command.deadline }])
    }
    fn reply(_: &Offer, _: &AcceptLate) {}
}

#[test]
fn a_decide_that_compares_the_clock_with_a_deadline_is_proved_for_every_time() {
    let proof = Prove::new(Offers).run();
    assert!(proof.verdict("AcceptedInTime", "Accept").unwrap().is_proved(), "{proof}");
    assert_eq!(proof.command("Accept").unwrap().accepted, Some(true), "{proof}");
    // Without the check, the clock past the deadline breaks it.
    let Verdict::Violated(found) = proof.verdict("AcceptedInTime", "AcceptLate").unwrap() else {
        panic!("accepting past the deadline breaks the rule\n{proof}")
    };
    let now = Timestamp::parse(&found.now).expect("the clock as a time");
    let deadline = found
        .command
        .strip_prefix("AcceptLate { deadline: \"")
        .and_then(|rest| rest.strip_suffix("\" }"))
        .and_then(Timestamp::parse);
    assert!(deadline.is_some_and(|by| now > by), "{proof}");
}

/// The counterexample's steps, as the prover prints them, pasted into a
/// story: its values hold times, which read as written.
#[test]
#[story]
fn a_counterexample_whose_values_hold_a_time_pastes_into_a_story() {
    use OfferEvent::Accepted;
    let proof = Prove::new(Offers).run();
    let Verdict::Violated(found) = proof.verdict("AcceptedInTime", "AcceptLate").unwrap() else {
        panic!("{proof}")
    };
    let printed: Vec<String> = found.steps.iter().map(ToString::to_string).collect();
    assert_eq!(
        printed,
        [
            ".clock(\"1970-01-01T00:00:00.039Z\")",
            "// from Offer { accepted: None, deadline: None }, a state the rules allow",
            ".when(AcceptLate { deadline: \"1969-12-31T23:59:59.974Z\" })",
            ".then(&Offers::at(\"one\"), [Accepted { deadline: \"1969-12-31T23:59:59.974Z\" }])",
        ],
        "{proof}"
    );
    // Those four lines, pasted. The state they start from is a fresh
    // offer's: on the model, AcceptLate records what the proof found, and
    // held to its invariants, the model refuses it.
    let pasted = Story::new()
        .clock("1970-01-01T00:00:00.039Z")
        // from Offer { accepted: None, deadline: None }, a state the rules allow
        .when(AcceptLate { deadline: "1969-12-31T23:59:59.974Z" })
        .then(&Offers::at("one"), [Accepted { deadline: "1969-12-31T23:59:59.974Z" }]);
    // It writes itself back as those lines, but for the state they start from: a comment, which
    // a story cannot run.
    let steps = printed.iter().filter(|line| !line.starts_with("//"));
    let written =
        std::iter::once("Story::new()".to_string()).chain(steps.map(|line| format!("    {line}")));
    assert_eq!(pasted.to_string(), written.collect::<Vec<_>>().join("\n"));
    let model = || InMemory::new(Model::builder("Offers").aggregate(Offers).build().unwrap());
    pasted.check_on(&model());
    let failed = pasted.outcome_on(&model().enforce_invariants()).expect_err("it breaks the rule");
    assert_eq!(
        failed.reason(),
        "When: AcceptLate would leave Offers/one breaking its invariant 'AcceptedInTime'"
    );
}

#[test]
fn an_evolve_that_stores_the_commit_time_is_proved() {
    // `Offers::evolve` stores `envelope.at()`; the rule reads it back
    // against the deadline `decide` compared the clock with.
    let proof = Prove::new(Offers).run();
    assert!(proof.verdict("AcceptedInTime", "Accept").unwrap().is_proved(), "{proof}");
    let Verdict::Violated(found) = proof.verdict("AcceptedInTime", "AcceptLate").unwrap() else {
        panic!("{proof}")
    };
    assert!(
        found.after.contains(&format!("accepted: Some({:?})", found.now)),
        "the state after holds the commit time, the clock's\n{proof}"
    );
}

/// Records a negative amount before the year turns, and a positive one after:
/// the rule is broken at some times only.
#[derive(Block)]
pub(crate) struct Seasons;

impl Aggregate for Seasons {
    type State = Tally;
    type Event = Int;
    type Commands = Early;
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Early;

impl Handles<Early> for Seasons {
    fn target(_: &Early) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Early, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![if cx.now() < NEW_YEAR { Int::new(-1) } else { Int::new(1) }])
    }
    fn reply(_: &Tally, _: &Early) {}
}

#[test]
#[story]
fn a_rule_broken_at_some_times_only_is_violated_at_a_time_the_printed_story_reproduces() {
    let proof = Prove::new(Seasons).run();
    let Verdict::Violated(found) = proof.verdict("NonNegative", "Early").unwrap() else {
        panic!("before the year turns, Early records a negative tally\n{proof}")
    };
    let now = Timestamp::parse(&found.now).expect("the clock as a time");
    assert!(now < NEW_YEAR, "{proof}");
    assert_eq!(
        found.steps.first().map(ToString::to_string),
        Some(format!(".clock({:?})", found.now)),
        "{proof}"
    );
    assert_eq!(
        found.steps.last().map(ToString::to_string).as_deref(),
        Some(".then(&Seasons::at(\"one\"), [-1])"),
        "{proof}"
    );
    // The printed steps, with a history that reaches a state put where the
    // comment says: the clock line makes Early record what the proof found.
    let model = InMemory::new(Model::builder("Seasons").aggregate(Seasons).build().unwrap());
    let printed = |scenario: Story| {
        scenario
            .given(&Seasons::at("one"), [Int::new(3)])
            .when(Early)
            .then(&Seasons::at("one"), [Int::new(-1)])
    };
    printed(Story::new().clock(now)).check_on(&model);
    // On the story's own clock, 2026-01-01, the year has turned already.
    let failure =
        printed(Story::new()).outcome_on(&model).expect_err("on 2026-01-01 Early records 1");
    let failure = failure.to_string();
    assert_snapshot!(
        "a_rule_broken_at_some_times_only_is_violated_at_a_time_the_printed_story_reproduces",
        failure
    );
}

#[test]
fn verify_leaves_a_rule_broken_at_some_times_only_unproved_with_the_clock_it_breaks_at() {
    // The proof's counterexample is before the year turns, and the search
    // starts after it (2026-01-01) with a clock that only moves forward: it
    // sends Early on its own clock, Early records 1, and the rule is only
    // checked. The proof's counterexample says when it breaks.
    let model = InMemory::new(Model::builder("Seasons").aggregate(Seasons).build().unwrap());
    let not = Verify::new(&model)
        .commands([act(Early)])
        .prove(Prove::new(Seasons))
        .require_proved([RuleId::new("Seasons", "NonNegative")])
        .run()
        .expect_err("NonNegative is only checked");
    let rule = not
        .report()
        .rule(&RuleId::new("Seasons", "NonNegative"))
        .unwrap_or_else(|| panic!("{not}"));
    assert_eq!(rule.standing(), Standing::Checked, "{not}");
    let Some(Unproved::Verdict { command: "Early", verdict: Verdict::Violated(found) }) =
        &rule.unproved()
    else {
        panic!("{not}")
    };
    assert!(Timestamp::parse(&found.now).is_some_and(|now| now < NEW_YEAR), "{not}");
    assert!(not.message().contains(&format!(".clock({:?})", found.now)), "{}", not.message());
    assert_snapshot!(
        "verify_leaves_a_rule_broken_at_some_times_only_unproved_with_the_clock_it_breaks_at",
        not.message()
    );
}

/// 2030-01-01T00:00:00Z: later than the search starts (2026-01-01).
const LATER: Timestamp = Timestamp::from_millis(1_893_456_000_000);

/// Records a negative tally from 2030 on, and a positive one before: the rule
/// is broken at some times only, each after the search starts.
#[derive(Block)]
pub(crate) struct Futures;

impl Aggregate for Futures {
    type State = Tally;
    type Event = Int;
    type Commands = Late;
    fn evolve(_: Tally, seen: &Int, _: &Envelope<'_>) -> Tally {
        Tally { seen: *seen }
    }
    fn invariants() -> Vec<Invariant<Tally>> {
        vec![Invariant::new("NonNegative", rule!(|t| t.seen >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Late;

impl Handles<Late> for Futures {
    fn target(_: &Late) -> String {
        "one".to_string()
    }
    fn decide(_: &Tally, _: &Late, cx: &Cx<'_>) -> Result<Vec<Int>, Infallible> {
        Ok(vec![if cx.now() >= LATER { Int::new(-1) } else { Int::new(1) }])
    }
    fn reply(_: &Tally, _: &Late) {}
}

#[test]
#[story]
fn verify_sends_a_counterexample_at_its_time_and_breaks_a_rule_broken_at_later_times_only() {
    // On the search's own clock (2026) Late records 1. The proof's
    // counterexample is at a time from 2030 on: the search moves its clock
    // there before it sends Late, and the rule is broken, with a story.
    let model = InMemory::new(Model::builder("Futures").aggregate(Futures).build().unwrap());
    let not = Verify::new(&model)
        .commands([act(Late)])
        .prove(Prove::new(Futures))
        .run()
        .expect_err("Late breaks NonNegative from 2030 on");
    let rule = not
        .report()
        .rule(&RuleId::new("Futures", "NonNegative"))
        .unwrap_or_else(|| panic!("{not}"));
    assert_eq!(rule.standing(), Standing::Broken, "{not}");
    assert_snapshot!(
        "verify_sends_a_counterexample_at_its_time_and_breaks_a_rule_broken_at_later_times_only",
        not.message()
    );
    let story_of =
        rule.breach().map_or_else(|| panic!("{not}"), |breach| breach.sequence().steps());
    let (at, now) = (story_of.iter().enumerate())
        .find_map(|(at, step)| match step {
            ScriptStep::Clock(now) => Some((at, *now)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the story moves the clock\n{not}"));
    assert_eq!(story_of.get(at + 1), Some(&ScriptStep::When("Late")), "{not}");
    assert!(now >= LATER, "{not}");
    // The printed story runs as it says: at that time Late records -1.
    Story::new().clock(now).when(Late).then(&Futures::at("one"), [Int::new(-1)]).check_on(&model);
}

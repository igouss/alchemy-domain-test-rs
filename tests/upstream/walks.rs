//! Mirrors `test/Walks.test.ts`: every sequence of a few commands is run.
//! A rule that takes more commands to break is out of their reach, so
//! longer sequences are run too: walks of commands picked at random, from a
//! seed.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Report, RuleId, Standing};

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Rung {
    pub rung: i64,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ClimberEvent {
    Climbed,
    Rested,
}

pub struct Climber;

impl Aggregate for Climber {
    const NAME: &'static str = "Climber";
    type State = Rung;
    type Event = ClimberEvent;
    type Commands = (Climb, Rest);
    fn evolve(climber: Rung, event: &ClimberEvent, _: &Envelope<'_>) -> Rung {
        match event {
            ClimberEvent::Climbed => Rung {
                rung: climber.rung + 1,
            },
            ClimberEvent::Rested => climber,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Climb {
    pub id: String,
}

impl Command for Climb {
    const NAME: &'static str = "Climb";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Climb> for Climber {
    fn target(command: &Climb) -> String {
        command.id.clone()
    }
    fn decide(_: &Rung, _: &Climb, _: &Cx<'_>) -> Result<Vec<ClimberEvent>, Never> {
        Ok(vec![ClimberEvent::Climbed])
    }
    fn reply(_: &Rung, _: &Climb) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Rest {
    pub id: String,
}

impl Command for Rest {
    const NAME: &'static str = "Rest";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Rest> for Climber {
    fn target(command: &Rest) -> String {
        command.id.clone()
    }
    fn decide(_: &Rung, _: &Rest, _: &Cx<'_>) -> Result<Vec<ClimberEvent>, Never> {
        Ok(vec![ClimberEvent::Rested])
    }
    fn reply(_: &Rung, _: &Rest) {}
}

/// The rung the ladder ends at.
const TOP: i64 = 5;

/// A ladder nobody is meant to reach the top of. One climb is one rung, so
/// the rule breaks only after five climbs: more commands than a search of
/// every sequence goes through.
fn ladder() -> Verify {
    let model = Model::builder("Ladder")
        .aggregate::<Climber>()
        .invariant("NobodyReachesTheTop", |ladder| {
            (ladder.instances::<Climber>()).all(|(_, climber)| climber.rung < TOP)
        })
        .build()
        .expect("the ladder is well defined");
    Verify::new(&Story::new(model)).commands([
        act(Climb { id: "c-1".into() }),
        act(Rest { id: "c-1".into() }),
    ])
}

fn top() -> RuleId {
    RuleId::new("Ladder", "NobodyReachesTheTop")
}

/// The commands of the story that breaks the ladder's rule, by name.
fn climbs(report: &Report) -> Vec<&str> {
    let rule = (report.rules.iter())
        .find(|rule| rule.id == top())
        .expect("the ladder's rule is in the report");
    (rule.story.iter().flatten())
        .filter_map(ScriptStep::command)
        .filter_map(|command| command.split([' ', '(']).next())
        .collect()
}

fn outcome(verify: Verify) -> Report {
    verify.run().unwrap_or_else(|not| *not.report)
}

/// Mirrors "a rule that takes five commands to break is found by a walk,
/// and not by two commands".
#[test]
fn a_rule_five_commands_break_is_found_by_a_walk_and_not_by_two_commands() {
    let short = ladder()
        .walks(0, 0)
        .run()
        .expect("two commands never reach the top");
    assert_eq!(short.rules[0].standing, Standing::Checked);
    assert_eq!(short.rules[0].seen, 10);
    let walked = outcome(ladder().walks(40, 12));
    // Five climbs by one climber: the shortest walk found that breaks it.
    assert_eq!(climbs(&walked), ["Climb"; 5]);
    assert_eq!(walked.rules[0].standing, Standing::Broken);
    assert_eq!(walked.sequences, 46);
}

/// Mirrors "the same seed walks the same way". One walk of eight commands
/// reaches the top from seed 0, and not from seed 1.
#[test]
fn the_same_seed_walks_the_same_way() {
    let walk = |seed| outcome(ladder().walks(1, 8).seed(seed));
    let (first, again, other) = (walk(0), walk(0), walk(1));
    assert_eq!(climbs(&again), climbs(&first));
    assert_eq!(
        climbs(&first),
        ["Rest", "Climb", "Climb", "Climb", "Climb", "Climb"]
    );
    assert_eq!(other.rules[0].standing, Standing::Checked);
}

/// Mirrors "verifying a model walks it unless told not to". Every walk runs
/// on the real model: there is no reading of it to agree with.
#[test]
fn verifying_a_model_walks_it_unless_told_not_to() {
    let not = ladder().run().expect_err("a walk reaches the top");
    assert_eq!(
        not.message,
        [
            "Ladder.NobodyReachesTheTop (model invariant) is broken: it does not hold with nothing left to react",
            "  The sequence that breaks it, as a story:",
            "    story.scenario()",
            "        .when(Climb { id: \"c-1\" })",
            "        .when(Climb { id: \"c-1\" })",
            "        .when(Climb { id: \"c-1\" })",
            "        .when(Climb { id: \"c-1\" })",
            "        .when(Climb { id: \"c-1\" })",
            "",
            "  ✗ Ladder.NobodyReachesTheTop (model invariant): broken, looked at 2410 times",
            "  206 sequences run",
        ]
        .join("\n")
    );
    // The six sequences of up to two commands, then the 200 walks.
    assert_eq!(not.report.sequences, 206);
    let passed = ladder()
        .walks(0, 0)
        .run()
        .expect("two commands never reach the top");
    assert_eq!(passed.rules[0].standing, Standing::Checked);
    let ran = outcome(ladder().walks(10, 12));
    assert_eq!(ran.sequences, 16);
}

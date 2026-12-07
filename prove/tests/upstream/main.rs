//! Upstream's Verify tests (`packages/domain/test/*.test.ts`) that need the
//! prover, mirrored with `Prove`: one module per upstream file, under the
//! names `tests/upstream/` uses for the same files, each test naming the one
//! it mirrors. Upstream's explorer picks each command's input itself; here
//! the search is given them (`commands`), and the proof varies them. The
//! counter `verify` and `transitions` share is here
//! (`test/fixtures/Counter.aggregate.ts`).

mod guards;
mod time;
mod transitions;
mod verify;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Action, Report, Rule, RuleId};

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

// ------------------------------------------------------------ a counter

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct CounterState {
    pub count: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CounterEvent {
    Counted { by: Int },
    Cleared,
}

/// A counter whose state is always one its invariant allows, and which
/// still does what it says it never does: `Clear` takes the count down.
/// (Upstream's `CountsWhatItWasAsked` reads the command and
/// `OnlyAnAdminClears` the sender: a transition here reads the states only.)
#[derive(Debug)]
pub struct Counter;

impl Aggregate for Counter {
    const NAME: &'static str = "Counter";
    type State = CounterState;
    type Event = CounterEvent;
    type Commands = (Count, Clear);
    fn evolve(counter: CounterState, event: &CounterEvent, _: &Envelope<'_>) -> CounterState {
        match event {
            CounterEvent::Counted { by } => CounterState {
                count: counter.count + *by,
            },
            CounterEvent::Cleared => CounterState { count: Int::new(0) },
        }
    }
    fn invariants() -> Vec<Invariant<CounterState>> {
        vec![Invariant::new("NotNegative", |counter| counter.count >= 0)]
    }
    fn transitions() -> Vec<Transition<CounterState>> {
        vec![Transition::new("NeverGoesDown", |before, after| {
            after.count >= before.count
        })]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Count {
    pub id: Str,
    /// Upstream's `Positive`.
    #[symbolic(range = 1..=i64::MAX)]
    pub by: Int,
}

impl Command for Count {
    const NAME: &'static str = "Count";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Count> for Counter {
    fn target(command: &Count) -> String {
        command.id.to_string()
    }
    fn decide(_: &CounterState, command: &Count, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Never> {
        Ok(vec![CounterEvent::Counted { by: command.by }])
    }
    fn reply(_: &CounterState, _: &Count) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Clear {
    pub id: Str,
}

impl Command for Clear {
    const NAME: &'static str = "Clear";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Clear> for Counter {
    fn target(command: &Clear) -> String {
        command.id.to_string()
    }
    fn decide(counter: &CounterState, _: &Clear, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Never> {
        Ok(if counter.count == 0 {
            Vec::new()
        } else {
            vec![CounterEvent::Cleared]
        })
    }
    fn reply(_: &CounterState, _: &Clear) {}
}

fn counters() -> Story {
    Story::new(
        Model::builder("Counters")
            .aggregate::<Counter>()
            .build()
            .expect("the counter is well defined"),
    )
}

/// What callers send a counter: count one, and clear.
fn count_and_clear() -> [Action; 2] {
    [
        act(Count {
            id: "c-1".into(),
            by: 1.into(),
        }),
        act(Clear { id: "c-1".into() }),
    ]
}

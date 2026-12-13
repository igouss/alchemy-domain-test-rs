//! Upstream's Verify tests (`packages/domain/test/*.test.ts`) that need the
//! prover, mirrored with `Prove`: one module per upstream file, under the
//! names `tests/upstream/` uses for the same files, each test naming the one
//! it mirrors. Upstream's explorer picks each command's input itself; here
//! the search is given them (`commands`), and the proof varies them. The
//! counter `verify` and `transitions` share is here
//! (`test/fixtures/Counter.aggregate.ts`).

mod guards;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod time;
mod transitions;
mod verify;

use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::{Action, Report, Rule, RuleId};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, DefinitionError, Envelope, Handles, InMemory, Int, Invariant,
    Message, Model, RequestContext, Str, Symbolic, act, rule, story,
};
use std::convert::Infallible;

fn rule<'a>(report: &'a Report, id: &RuleId) -> &'a Rule {
    report.rule(id).unwrap_or_else(|| panic!("no rule {id} in {report}"))
}

/// The commands of a rule's story, by name.
fn commands(rule: &Rule) -> Vec<&str> {
    (rule.breach().map(|breach| breach.sequence().steps()).into_iter().flatten())
        .filter_map(ScriptStep::command)
        .filter_map(|command| command.split([' ', '(']).next())
        .collect()
}

// ------------------------------------------------------------ a counter

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
struct CounterState {
    count: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum CounterEvent {
    Counted { by: Int },
    Cleared,
}

/// Who sends a command (upstream's `Operator`, which its `Desk` middleware provides).
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub(crate) struct Operator {
    admin: bool,
}

impl RequestContext for Operator {}

/// A counter whose state is always one its invariant allows, and which
/// still does two things it says it never does: `Clear` takes the count
/// down, and anyone may send it.
#[derive(Debug, Block)]
pub(crate) struct Counter;

impl Aggregate for Counter {
    type State = CounterState;
    type Event = CounterEvent;
    type Commands = (Count, Clear);
    fn evolve(counter: CounterState, event: &CounterEvent, _: &Envelope<'_>) -> CounterState {
        match event {
            CounterEvent::Counted { by } => CounterState { count: counter.count + *by },
            CounterEvent::Cleared => CounterState { count: Int::new(0) },
        }
    }
    fn invariants() -> Vec<Invariant<CounterState>> {
        vec![Invariant::new("NotNegative", rule!(|counter| counter.count >= 0))]
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![
            Transition::new(
                "NeverGoesDown",
                rule!(|step| step.after().count >= step.before().count),
            ),
            Transition::new(
                "CountsWhatItWasAsked",
                rule!(|step| {
                    step.command::<Count>()
                        .is_none_or(|count| step.after().count == step.before().count + count.by)
                }),
            ),
            Transition::new(
                "OnlyAnAdminClears",
                rule!(|step| {
                    step.command::<Clear>().is_none()
                        || step.get::<Operator>().is_some_and(|operator| operator.admin)
                }),
            ),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(context = Operator)]
struct Count {
    id: Str,
    /// Upstream's `Positive`.
    #[symbolic(range = 1..=i64::MAX)]
    pub(crate) by: Int,
}

impl Handles<Count> for Counter {
    fn target(command: &Count) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &CounterState,
        command: &Count,
        _: &Cx<'_, Operator>,
    ) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(vec![CounterEvent::Counted { by: command.by }])
    }
    fn reply(_: &CounterState, _: &Count) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(context = Operator)]
struct Clear {
    id: Str,
}

impl Handles<Clear> for Counter {
    fn target(command: &Clear) -> String {
        command.id.to_string()
    }
    fn decide(
        counter: &CounterState,
        _: &Clear,
        _: &Cx<'_, Operator>,
    ) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(if counter.count == 0 { Vec::new() } else { vec![CounterEvent::Cleared] })
    }
    fn reply(_: &CounterState, _: &Clear) {}
}

fn counters() -> Result<InMemory, DefinitionError> {
    Model::builder("Counters").aggregate(Counter).build().map(InMemory::new)
}

/// What callers send a counter: count one, and clear.
#[story]
fn count_and_clear() -> [Action; 2] {
    [act(Count { id: "c-1", by: 1 }), act(Clear { id: "c-1" })]
}

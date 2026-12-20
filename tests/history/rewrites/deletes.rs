//! A delete removes an instance whatever its invariants say of the state it
//! leaves; a rewrite that leaves the same state is refused.

use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::{
    Aggregate, Block, Envelope, InMemory, Invariant, Message, Model, Story, rule, story,
};

#[derive(Clone, Debug, PartialEq, Message)]
enum TallyEvent {
    Counted,
}

/// Counts what it recorded; an instance that counted nothing breaks its invariant.
#[derive(Block)]
struct Tally;

impl Aggregate for Tally {
    type State = u32;
    type Event = TallyEvent;
    type Commands = ();
    fn evolve(count: u32, _: &TallyEvent, _: &Envelope<'_>) -> u32 {
        count + 1
    }
    fn invariants() -> Vec<Invariant<u32>> {
        vec![Invariant::new("CountedOnce", rule!(|count: &u32| *count > 0))]
    }
}

/// Removes a tally.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DropTally;

impl Rewrite for DropTally {
    type Aggregate = Tally;
    const DELETES: bool = true;
}

/// Removes every count, leaving the tally as it started.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct Uncount;

impl Rewrite for Uncount {
    type Aggregate = Tally;
    fn event(&self, _: &TallyEvent, _: &Envelope<'_>) -> Option<TallyEvent> {
        None
    }
}

fn tallies() -> InMemory {
    InMemory::new(
        Model::builder("Tallies")
            .aggregate(Tally)
            .rewrite::<DropTally>()
            .rewrite::<Uncount>()
            .build()
            .expect("a model"),
    )
}

#[test]
#[story]
fn a_delete_breaks_no_invariant_where_a_rewrite_leaving_the_same_state_is_refused() {
    let tally = Tally::at("t-1");
    Story::new()
        .given(&tally, [TallyEvent::Counted])
        .rewrite(&tally, DropTally)
        .state(&tally, 0)
        .check_on(&tallies());
    let failed = Story::new()
        .given(&tally, [TallyEvent::Counted])
        .rewrite(&tally, Uncount)
        .outcome_on(&tallies())
        .expect_err("the rewrite is refused");
    assert_eq!(failed.step(), Some(2));
    assert_eq!(
        failed.reason(),
        "Rewrite: Uncount would leave Tally/t-1 breaking its invariant 'CountedOnce'"
    );
}

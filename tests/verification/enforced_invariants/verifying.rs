//! `Verify` holds every commit to every rule itself: a story that enforces
//! invariants refuses nothing it searches, and it finds the same break.

use super::{Spend, purses};
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{InMemory, Verify, act, story};

#[story]
fn standing(story: &InMemory) -> Standing {
    let not = Verify::new(story)
        .commands([act(Spend { purse: "p-1", amount: 5 })])
        .run()
        .expect_err("a spend from an empty purse breaks its invariant");
    let rule = RuleId::new("Purse", "NeverNegative");
    (not.report().rules().iter())
        .find(|found| found.id() == Some(&rule))
        .expect("the purse's invariant is in the report")
        .standing()
}

#[test]
fn verify_finds_the_break_whether_the_story_enforces_invariants_or_not() {
    assert_eq!(standing(&InMemory::new(purses())), Standing::Broken);
    assert_eq!(standing(&InMemory::new(purses()).enforce_invariants()), Standing::Broken);
}

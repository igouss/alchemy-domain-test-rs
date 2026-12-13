//! A model's rule reads what the model holds besides its instances: what a view emitted, a
//! stream's entries, and the clock.

use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::{InMemory, Model, Timestamp, Verify, act, rule, story};
use bank_domain::*;

/// An account opened and paid into, held to three rules, each broken only
/// by what it reads: a large movement emitted, a balance card written, the
/// clock moved.
#[test]
#[story]
fn a_rule_reads_what_views_emitted_stream_entries_and_the_clock() {
    let model = Model::builder("Reads")
        .aggregate(Account)
        .view(LargeMovements)
        .projection(|_| BalanceCards)
        .stream(BalanceCard)
        .invariant(
            "NoLargeMovementIsEmitted",
            rule!(|reads| reads.emitted(LargeMovements, "a-1").is_empty()),
        )
        .invariant(
            "NoBalanceCardIsWritten",
            rule!(|reads| reads.entries(BalanceCard, "a-1").is_empty()),
        )
        .invariant(
            "TheClockStandsStill",
            rule!(|reads| {
                reads.now() == Timestamp::parse("2026-01-01T00:00:00Z").expect("a time")
            }),
        )
        .build()
        .expect("the reads are well defined");
    let later = Timestamp::parse("2026-01-02T00:00:00Z").expect("a time");
    let not = Verify::new(&InMemory::new(model))
        .provide(CurrentActor::Customer("sam"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(DepositMoney { account_id: "a-1", amount: 2000 }),
            act(DepositMoney { account_id: "a-1", amount: 10 }).at(later),
        ])
        .walks(0, 0)
        .run()
        .expect_err("each read finds what breaks its rule");
    let standing = |name| {
        not.report()
            .rule(&RuleId::new("Reads", name))
            .map(alchemy_domain_test::verify::Rule::standing)
    };
    for name in ["NoLargeMovementIsEmitted", "NoBalanceCardIsWritten", "TheClockStandsStill"] {
        assert_eq!(standing(name), Some(Standing::Broken), "{name}: {not}");
    }
}

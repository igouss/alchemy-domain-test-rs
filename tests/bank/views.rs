//! Views on the bank: a view emits events with its state, folds other views and every source
//! its type lists into one key space, and folds only views of the model, with no cycle.

use super::in_memory;
use crate::opened::opened_by;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::block::Origin;
use alchemy_domain_test::model::{BlockKind, BlockRef, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::verify::{RuleId, Standing};
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{
    Aggregate, Effects, Fold, Folds, InMemory, Int, Message, Model, Policy, Reacts, Story, Trigger,
    Verify, View, act, rule, story,
};
use bank_domain::*;

/// A transfer from one account to another, as its customer requested it.
fn requested(from: &str, to: &str, amount: u32) -> TransferEvent {
    TransferEvent::Requested {
        from: from.into(),
        to: to.into(),
        amount: Cents::new(amount),
        requested_by: CurrentActor::Customer(from.into()),
        needs_approval: false,
    }
}

#[test]
#[story]
fn a_view_emits_events_with_its_state() {
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 },
                AccountEvent::MoneyDeposited { amount: 10, balance_after: 5010 },
            ],
        )
        .when(DepositMoney { account_id: "a-1", amount: 2000 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 2000, balance_after: 7010 }])
        .emitted(
            LargeMovements,
            "a-1",
            [
                MovementEvent::LargeMovement { amount: 5000 },
                MovementEvent::LargeMovement { amount: 2000 },
            ],
        )
        .emitted_is(LargeMovements, "a-1", |entries| {
            entries.iter().map(|e| e.state.large).eq([1, 2])
        })
        .emitted_nothing(LargeMovements, "a-2")
        .view(LargeMovements, "a-1", Movements { large: 2 })
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_stateless_view_folds_another_views_events_and_state() {
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }],
        )
        .emitted_nothing(RepeatedMovements, "a-1")
        .when(DepositMoney { account_id: "a-1", amount: 1000 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 1000, balance_after: 6000 }])
        .emitted(RepeatedMovements, "a-1", [RepeatEvent::RepeatedLargeMovements { count: 2 }])
        .view(RepeatedMovements, "a-1", ())
        .check_on(&in_memory());
}

/// Whenever an account makes its third large movement, freeze it: a policy
/// on a view's emitted events, reading the view's state from the trigger.
#[derive(Policy)]
#[policy(sources(Emitted<LargeMovements>))]
struct MovementReview;

impl Reacts<Emitted<LargeMovements>> for MovementReview {
    fn reacts_to(event: &MovementEvent) -> bool {
        matches!(event, MovementEvent::LargeMovement { .. })
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<LargeMovements>>) {
        if trigger.state.large == 3 {
            let cx = cx.with(CurrentActor::System("MovementReview".into()));
            let freeze = FreezeAccount {
                account_id: trigger.source.id().into(),
                reason: "three large movements".into(),
            };
            let _ = cx.send(freeze).await;
        }
    }
}

#[test]
#[story]
fn a_policy_reacts_to_a_views_events_with_its_state() {
    let model = Model::builder("Review")
        .aggregate(Account)
        .view(LargeMovements)
        .policy(|_| MovementReview)
        .build()
        .expect("a model");
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 1000, balance_after: 1000 },
                AccountEvent::MoneyDeposited { amount: 1000, balance_after: 2000 },
            ],
        )
        .when(DepositMoney { account_id: "a-1", amount: 1000 })
        .then(
            &a1,
            [
                AccountEvent::MoneyDeposited { amount: 1000, balance_after: 3000 },
                AccountEvent::AccountFrozen {
                    reason: "three large movements",
                    by: CurrentActor::System("MovementReview"),
                },
            ],
        )
        .state_is(&a1, |account| account.as_open().is_some_and(|open| open.frozen.is_some()))
        .check_on(&InMemory::new(model));
}

#[test]
#[story]
fn a_view_keys_events_by_its_sources_state() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    Story::new()
        .given(
            &a1,
            [
                AccountEvent::MoneyDeposited { amount: 1000, balance_after: 1000 },
                AccountEvent::MoneyDeposited { amount: 2000, balance_after: 3000 },
            ],
        )
        .given(
            &a2,
            [
                AccountEvent::MoneyDeposited { amount: 1500, balance_after: 1500 },
                AccountEvent::MoneyDeposited { amount: 10, balance_after: 1510 },
            ],
        )
        .view(MovementTiers, "1", 2)
        .view(MovementTiers, "2", 1)
        .view_none(MovementTiers, "3")
        .check_on(&in_memory());
}

#[test]
#[story]
fn routes_share_one_key_space() {
    let (t1, t2) = (Transfer::at("t-1"), Transfer::at("t-2"));
    Story::new()
        .given(&t1, [requested("a-1", "a-2", 300)])
        .view(TransferParties, "a-1", PartyTotals { out: 300, r#in: 0 })
        .view(TransferParties, "a-2", PartyTotals { out: 0, r#in: 300 })
        .emitted(TransferParties, "a-1", [PartyEvent::PaysOut { amount: 300 }])
        .emitted(TransferParties, "a-2", [PartyEvent::PaidIn { amount: 300 }])
        // Both routes reach one key: one after another, in the order given.
        .given(&t2, [requested("a-1", "a-1", 50)])
        .view(TransferParties, "a-1", PartyTotals { out: 350, r#in: 50 })
        .emitted_is(TransferParties, "a-1", |entries| {
            entries.iter().map(|e| e.state.clone()).eq([
                PartyTotals { out: 300, r#in: 0 },
                PartyTotals { out: 350, r#in: 0 },
                PartyTotals { out: 350, r#in: 50 },
            ])
        })
        .check_on(&in_memory());
}

#[test]
#[story]
fn the_wrong_emitted_events_show_expected_and_actual() {
    let a1 = Account::at("a-1");
    let failure = Story::new()
        .given(
            &a1,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }],
        )
        .emitted(LargeMovements, "a-1", [MovementEvent::LargeMovement { amount: 4000 }])
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "Emitted: LargeMovements(a-1)\n  expected [MovementEvent::LargeMovement { amount: 4000 }]\n  actual   [MovementEvent::LargeMovement { amount: 5000 }]"
    );
}

#[derive(View)]
#[view(sources(Emitted<Pong>))]
struct Ping;
#[derive(View)]
#[view(sources(Emitted<Ping>))]
struct Pong;
impl Folds<Emitted<Pong>> for Ping {}
impl Folds<Emitted<Ping>> for Pong {}

#[test]
#[story]
fn views_must_fold_views_of_the_model_and_no_cycle() {
    let problems = Model::builder("Loop")
        .aggregate(Account)
        .view(Ping)
        .view(Pong)
        .view(RepeatedMovements)
        .policy(|_| MovementReview)
        .build()
        .err()
        .unwrap()
        .problems;
    assert_eq!(
        problems,
        [
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "RepeatedMovements" },
                missing: MissingSource::NoView("LargeMovements"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::Policy, name: "MovementReview" },
                missing: MissingSource::NoView("LargeMovements"),
            },
            DefinitionProblem::ViewCycle(vec!["Ping", "Pong", "Ping"]),
        ]
    );
}

/// What each account did, from two aggregates: what it deposited, and what
/// it asked to transfer out.
#[derive(Clone, Debug, Default, PartialEq, Message)]
struct Activity {
    deposited: Int,
    sent: Int,
}

/// A view over two sources, both listed on its type.
#[derive(View)]
#[view(state = Activity, sources(Account, Transfer))]
struct MoneyFlows;
impl Folds<Account> for MoneyFlows {
    fn fold(mut state: Activity, fold: &Fold<'_, Account>) -> Activity {
        if let AccountEvent::MoneyDeposited { amount, .. } = fold.event {
            state.deposited += *amount;
        }
        state
    }
}
impl Folds<Transfer> for MoneyFlows {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::Requested { from, .. } => vec![To::key(from)],
            _ => vec![],
        }
    }
    fn fold(mut state: Activity, fold: &Fold<'_, Transfer>) -> Activity {
        if let TransferEvent::Requested { amount, .. } = fold.event {
            state.sent += *amount;
        }
        state
    }
}

#[test]
#[story]
fn a_view_folds_every_source_its_type_lists_into_one_key_space() {
    let model = Model::builder("Activity")
        .aggregate(Account)
        .aggregate(Transfer)
        .view(MoneyFlows)
        .build()
        .expect("a model");
    let (a1, t1) = (Account::at("a-1"), Transfer::at("t-1"));
    Story::new()
        .given(&a1, [AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 }])
        .view(MoneyFlows, "a-1", Activity { deposited: 500, sent: 0 })
        .given(&t1, [requested("a-1", "a-2", 200)])
        .view(MoneyFlows, "a-1", Activity { deposited: 500, sent: 200 })
        .view_none(MoneyFlows, "a-2")
        .check_on(&InMemory::new(model));
}

/// A view that lists one source twice.
#[derive(View)]
#[view(sources(Account, Account))]
struct Echoes;
impl Folds<Account> for Echoes {}

#[test]
#[story]
fn a_view_lists_each_source_once_and_is_registered_once() {
    let error = Model::builder("Doubled")
        .aggregate(Account)
        .view(Echoes)
        .view(AccountSummary)
        .view(AccountSummary)
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::SourceTwice {
                consumer: BlockRef { kind: Consumer::View, name: "Echoes" },
                origin: Origin::Aggregate("Account"),
            },
            DefinitionProblem::Duplicate(BlockRef {
                kind: BlockKind::View,
                name: "AccountSummary"
            }),
        ]
    );
    assert_eq!(
        error.to_string(),
        "the model Doubled is not well defined:\n  - the view Echoes folds the aggregate Account twice\n  - two views are named AccountSummary"
    );
}

#[test]
#[story]
fn a_rule_reads_what_a_view_emitted_per_key() {
    let model = Model::builder("Recorded")
        .aggregate(Account)
        .view(LargeMovements)
        .invariant(
            "NothingEmittedForA1",
            rule!(|world| world.emitted(LargeMovements, "a-1").is_empty()),
        )
        .invariant(
            "NothingEmittedForA2",
            rule!(|world| world.emitted(LargeMovements, "a-2").is_empty()),
        )
        .build()
        .expect("a model");
    let not = Verify::new(&InMemory::new(model))
        .provide(CurrentActor::Customer("sam"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(DepositMoney { account_id: "a-1", amount: 2000 }),
        ])
        .walks(0, 0)
        .run()
        .expect_err("a large deposit to a-1 is emitted");
    let standing = |name| {
        not.report()
            .rule(&RuleId::new("Recorded", name))
            .map(alchemy_domain_test::verify::Rule::standing)
    };
    assert_eq!(standing("NothingEmittedForA1"), Some(Standing::Broken), "{not}");
    assert_eq!(standing("NothingEmittedForA2"), Some(Standing::Checked), "{not}");
}

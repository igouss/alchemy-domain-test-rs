//! A compaction rolls an instance's history up, and a view key that folded
//! what it replaces keeps it; a roll-up that would lose state is refused.

use super::{forget_sam, in_memory};
use crate::opened::opened_by;
use alchemy_domain_test::block::StreamRef;
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::rewrite::{Batch, Compaction, Compacts};
use alchemy_domain_test::{
    Aggregate, Block, Defect, Effects, Exit, InMemory, Model, Policy, Reacts, Story, Str, Trigger,
    story,
};
use bank_domain::*;
use std::convert::Infallible;

#[test]
#[story]
fn a_compaction_rolls_the_history_up_and_views_keep_what_they_built() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 },
            ],
        )
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: 70,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 30 },
                }),
            }],
        )
        .state_is(&sam, |account| account.balance() == 70)
        // The key folded the events the roll-up replaces: it never folds the roll-up.
        .view(AccountHolder, "sam-1", Holder { owner: Some("sam"), balance: 70, folded: 3 })
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 75 }])
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_rewrite_after_a_compaction_reaches_what_the_views_kept() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .compact(&sam, BringForward)
        .rewrite(&sam, forget_sam())
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "",
                    balance: 100,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
                }),
            }],
        )
        // Rebuilt from the events the compaction removed, as the key folded them.
        .view(
            AccountHolder,
            "sam-1",
            Holder { owner: Some(Str::default()), balance: 100, folded: 2 },
        )
        .check_on(&in_memory());
}

/// Loses the account's state: nothing may change.
#[derive(Block)]
struct Forget;

impl Compaction for Forget {
    type Aggregate = Account;
    fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        Vec::new()
    }
}

impl Compacts<Forget> for Forget {}

#[test]
#[story]
fn a_compaction_that_would_lose_state_fails_the_story() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .compaction(Forget, |_| Forget)
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .compact(&sam, Forget)
        .outcome_on(&InMemory::new(model))
        .expect_err("the compaction is refused");
    assert_eq!(
        failed.reason(),
        "Compact: Forget would change the state of Account/sam-1: folding its roll-up from initial does not give the state back"
    );
}

/// Every account that recorded something, by id: it answers itself.
#[derive(Query)]
#[query(output = Vec<String>)]
struct KnownAccounts;

impl Answers<KnownAccounts> for KnownAccounts {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Vec<String>, Infallible> {
        Exit::Success(
            ask.world().instances(Account).map(|(account, _)| account.id().to_string()).collect(),
        )
    }
}

#[test]
#[story]
fn rewriting_or_compacting_an_instance_that_recorded_nothing_leaves_no_trace() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .rewrite::<ForgetOwner>()
        .compaction(BringForward, |_| BringForward)
        .query(KnownAccounts, |_| KnownAccounts)
        .build()
        .expect("a model");
    let (sam, nobody) = (Account::at("sam-1"), Account::at("nobody-1"));
    Story::new()
        .given(&sam, [opened_by("sam")])
        .rewrite(&nobody, forget_sam())
        .compact(&nobody, BringForward)
        .then_nothing(&nobody)
        .query(KnownAccounts, (), vec!["sam-1".to_string()])
        .check_on(&InMemory::new(model));
}

#[test]
#[story]
fn a_then_after_a_quiet_rewrite_or_compaction_sees_nothing_of_it() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(&sam, [opened_by("sam")])
        .provide(CurrentActor::System("bank"))
        .when(DepositMoney { account_id: "sam-1", amount: 100 })
        .quietly()
        .rewrite(&sam, forget_sam())
        .then_nothing(&sam)
        .check_on(&in_memory());
    Story::new()
        .given(&sam, [opened_by("sam")])
        .provide(CurrentActor::System("bank"))
        .when(DepositMoney { account_id: "sam-1", amount: 100 })
        .quietly()
        .compact(&sam, BringForward)
        .then_nothing(&sam)
        .state_is(&sam, |account| account.balance() == 100)
        .check_on(&in_memory());
}

/// Freezes an account on every event it records.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
struct FreezeOnEveryEvent;

impl Reacts<Account> for FreezeOnEveryEvent {
    fn reacts_to(_: &AccountEvent) -> bool {
        true
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let cx = cx.with(CurrentActor::System("Watch".into()));
        let freeze =
            FreezeAccount { account_id: trigger.source.id().into(), reason: "watched".into() };
        let _ = cx.send(freeze).await;
    }
}

#[test]
#[story]
fn a_policy_that_reacts_to_every_event_is_never_told_of_a_compactions_roll_up() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .policy(|_| FreezeOnEveryEvent)
        .compaction(BringForward, |_| BringForward)
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: 100,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
                }),
            }],
        )
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(
            &sam,
            [
                AccountEvent::MoneyDeposited { amount: 5, balance_after: 105 },
                AccountEvent::AccountFrozen {
                    reason: "watched",
                    by: CurrentActor::System("Watch"),
                },
            ],
        )
        .check_on(&InMemory::new(model));
}

/// Brings an account forward into an archive that is down.
struct ArchiveDown;

impl Compacts<BringForward> for ArchiveDown {
    fn archive(&self, _: &Batch<'_, Account>) -> Result<(), Defect> {
        Err(Defect::new("the archive is down"))
    }
}

#[test]
#[story]
fn a_compaction_whose_archive_fails_fails_the_story_and_removes_nothing() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .compaction(BringForward, |_| ArchiveDown)
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .compact(&sam, BringForward)
        .outcome_on(&InMemory::new(model))
        .expect_err("the archive is down");
    assert_eq!(failed.reason(), "Compact: BringForward failed: the archive is down");
    assert_eq!(
        failed.events(),
        [(
            StreamRef::aggregate("Account", "sam-1"),
            vec!["AccountOpened".to_string(), "MoneyDeposited".to_string()],
        )]
    );
}

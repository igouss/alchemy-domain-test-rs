//! A compaction rolls an instance's history up, and a view key that folded
//! what it replaces keeps it; a roll-up that would lose state is refused.

use super::{forget_sam, in_memory, opened};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
#[story]
fn a_compaction_rolls_the_history_up_and_views_keep_what_they_built() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 },
            ],
        )
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                owner: Some("sam"),
                balance: 70,
                flagged: false,
            }],
        )
        .state_is(&sam, |account| account.balance == 70)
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
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .compact(&sam, BringForward)
        .rewrite(&sam, forget_sam())
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                owner: Some(Str::default()),
                balance: 100,
                flagged: false,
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
struct Forget;

impl Compaction for Forget {
    const NAME: &'static str = "Forget";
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
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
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
struct KnownAccounts;

impl Query for KnownAccounts {
    const NAME: &'static str = "KnownAccounts";
    type Input = ();
    type Output = Vec<String>;
    type Rejection = Never;
}

impl Answers<KnownAccounts> for KnownAccounts {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Vec<String>, Never> {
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
        .given(&sam, [opened("sam")])
        .rewrite(&nobody, forget_sam())
        .compact(&nobody, BringForward)
        .then_nothing(&nobody)
        .query(KnownAccounts, (), vec!["sam-1".to_string()])
        .check_on(&InMemory::new(model));
}

#[test]
#[story]
fn a_policy_compacts_a_closed_period_and_its_view_keeps_what_it_built() {
    // Books.test.ts: the policy compacts as the event commits.
    #[derive(Default)]
    struct Archive;
    impl Policy for Archive {
        const NAME: &'static str = "Archive";
        fn sources(sources: &mut PolicySources<Self>) {
            sources.from::<Account>();
        }
    }
    impl Reacts<Account> for Archive {
        fn reacts_to(event: &AccountEvent) -> bool {
            matches!(event, AccountEvent::AccountFlagged { .. })
        }
        async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
            cx.compact(&trigger.source, BringForward)
                .await
                .expect("the roll-up carries the account");
        }
    }
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .view(AccountSummary)
        .policy(|_| Archive)
        .compaction(BringForward, |_| BringForward)
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .when(FlagAccount { account_id: "sam-1", risk: 90 })
        .state_is(&sam, |account| account.flagged && account.balance == 100)
        .view(AccountSummary, "sam-1", Summary { balance: 100, movements: 1 })
        .check_on(&InMemory::new(model));
}

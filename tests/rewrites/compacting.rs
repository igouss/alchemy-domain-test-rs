//! A compaction rolls an instance's history up, and a view key that folded
//! what it replaces keeps it; a roll-up that would lose state is refused.

use super::{deposit, deposited, forget_sam, opened, story};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn withdrawn(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyWithdrawn {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}

#[test]
fn a_compaction_rolls_the_history_up_and_views_keep_what_they_built() {
    let sam = Account::at("sam-1");
    story()
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(100, 100), withdrawn(30, 70)],
        )
        .compact::<BringForward>(&sam)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                owner: Some("sam".into()),
                balance: 70.into(),
                flagged: false,
            }],
        )
        .state_is(&sam, |account| account.balance == 70)
        // The key folded the events the roll-up replaces: it never folds the roll-up.
        .view::<AccountHolder>(
            "sam-1",
            Holder {
                owner: Some("sam".into()),
                balance: 70.into(),
                folded: 3,
            },
        )
        .when(deposit("sam-1", 5))
        .then(&sam, [deposited(5, 75)])
        .check();
}

#[test]
fn a_rewrite_after_a_compaction_reaches_what_the_views_kept() {
    let sam = Account::at("sam-1");
    story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .compact::<BringForward>(&sam)
        .rewrite(&sam, forget_sam())
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                owner: Some(Str::default()),
                balance: 100.into(),
                flagged: false,
            }],
        )
        // Rebuilt from the events the compaction removed, as the key folded them.
        .view::<AccountHolder>(
            "sam-1",
            Holder {
                owner: Some(Str::default()),
                balance: 100.into(),
                folded: 2,
            },
        )
        .check();
}

/// Loses the account's state: nothing may change.
#[derive(Default)]
struct Forget;

impl Compaction for Forget {
    const NAME: &'static str = "Forget";
    type Aggregate = Account;
    fn rollup(&self, _: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        Vec::new()
    }
}

#[test]
fn a_compaction_that_would_lose_state_fails_the_story() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .compaction::<Forget>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new(model)
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .compact::<Forget>(&sam)
        .outcome()
        .expect_err("the compaction is refused");
    assert_eq!(
        failed.reason(),
        "Compact: Forget would change the state of Account/sam-1: folding its roll-up from initial does not give the state back"
    );
}

/// Every account that recorded something, by id.
#[derive(Default)]
struct KnownAccounts;

impl Query for KnownAccounts {
    const NAME: &'static str = "KnownAccounts";
    type Input = ();
    type Output = Vec<String>;
    type Rejection = Never;
}

impl Answers for KnownAccounts {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Vec<String>, Never> {
        Exit::Success(
            ask.world()
                .instances::<Account>()
                .map(|(account, _)| account.id().to_string())
                .collect(),
        )
    }
}

#[test]
fn rewriting_or_compacting_an_instance_that_recorded_nothing_leaves_no_trace() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .rewrite::<ForgetOwner>()
        .compaction::<BringForward>()
        .query::<KnownAccounts>()
        .build()
        .expect("a model");
    let (sam, nobody) = (Account::at("sam-1"), Account::at("nobody-1"));
    Story::new(model)
        .scenario()
        .given(&sam, [opened("sam")])
        .rewrite(&nobody, forget_sam())
        .compact::<BringForward>(&nobody)
        .then_nothing(&nobody)
        .query::<KnownAccounts>((), vec!["sam-1".to_string()])
        .check();
}

#[test]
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
            cx.compact::<BringForward>(&trigger.source)
                .await
                .expect("the roll-up carries the account");
        }
    }
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .view::<AccountSummary>()
        .policy::<Archive>()
        .compaction::<BringForward>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    Story::new(model)
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .when(FlagAccount {
            account_id: "sam-1".into(),
            risk: 90.into(),
        })
        .state_is(&sam, |account| account.flagged && account.balance == 100)
        .view::<AccountSummary>(
            "sam-1",
            Summary {
                balance: 100.into(),
                movements: 1,
            },
        )
        .check();
}

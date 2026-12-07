//! A rewrite keeps, replaces or removes an instance's stored events, refolds
//! its state, rebuilds every view and hands each projection the inputs that
//! changed; one that breaks an invariant is refused.

use super::{deposit, deposited, forget_sam, opened, story};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use bank_domain::*;

fn card(balance: i64, movements: u32) -> CardEvent {
    CardEvent::BalanceChanged {
        balance: balance.into(),
        movements,
    }
}

fn holder_card(owner: &str, balance: i64) -> HolderCardEvent {
    HolderCardEvent::CardChanged {
        owner: owner.into(),
        balance: balance.into(),
    }
}

fn row(id: &str, account: &str, kind: MovementKind, amount: i64) -> LedgerRow {
    LedgerRow {
        id: id.to_string(),
        account: account.into(),
        kind,
        amount: amount.into(),
    }
}

#[test]
fn a_rewrite_changes_the_events_the_state_and_every_view() {
    let sam = Account::at("sam-1");
    story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .rewrite(&sam, forget_sam())
        .state_is(&sam, |account| account.owner == Some("".into()))
        .view::<AccountHolder>(
            "sam-1",
            Holder {
                owner: Some(Str::default()),
                balance: 100.into(),
                folded: 2,
            },
        )
        // What `given` recorded stays seen: a `then` sees only what commits later.
        .when(deposit("sam-1", 5))
        .then(&sam, [deposited(5, 105)])
        .check();
}

#[test]
fn an_event_no_then_saw_before_a_rewrite_step_is_still_new_after_it() {
    let sam = Account::at("sam-1");
    story()
        .scenario()
        .given(&sam, [opened("sam")])
        .when(deposit("sam-1", 100))
        .rewrite(&sam, forget_sam())
        .then(&sam, [deposited(100, 100)])
        .check();
}

#[test]
fn a_projection_follows_a_rewrite_of_what_its_view_read() {
    let sam = Account::at("sam-1");
    // The holder's card carried the name: the deposit itself is unchanged,
    // but what the holder view read when the card was appended is not.
    story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .rewrite(&sam, forget_sam())
        .streamed_nothing::<HolderCard>("sam-1")
        .check();
    story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .streamed::<HolderCard, _>("sam-1", [holder_card("sam", 100)])
        .check();
}

// A card is numbered by its input's position: a restated card by the row the
// rewrite added to the key's input log (InMemory.ts `reviseIntake`), after
// the two deposits; the deposit after it is the next row.
#[test]
fn a_projection_replaces_the_entries_it_appended_and_they_keep_their_seq() {
    let sam = Account::at("sam-1");
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(100, 100), deposited(50, 150)],
        )
        .rewrite(
            &sam,
            RestateBalances {
                balance_after: 7.into(),
            },
        )
        .streamed::<AccountCard, _>("sam-1", [card(7, 3), card(7, 4)])
        .state_is(&sam, |account| account.balance == 7)
        .view::<AccountSummary>(
            "sam-1",
            Summary {
                balance: 7.into(),
                movements: 2,
            },
        )
        .when(deposit("sam-1", 1))
        .then(&sam, [deposited(1, 8)])
        .streamed::<AccountCard, _>("sam-1", [card(8, 5)])
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    row("Account/sam-1:2", "sam-1", MovementKind::Deposit, 100),
                    row("Account/sam-1:3", "sam-1", MovementKind::Deposit, 50),
                    row("Account/sam-1:4", "sam-1", MovementKind::Deposit, 1),
                ]
        })
        .check();
}

#[test]
fn a_removed_event_leaves_a_gap_and_the_instance_keeps_its_version() {
    let sam = Account::at("sam-1");
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::AccountFlagged { risk: 90.into() },
                deposited(100, 100),
            ],
        )
        .rewrite(&sam, ClearFlags)
        .state_is(&sam, |account| !account.flagged && account.balance == 100)
        .when(deposit("sam-1", 5))
        .then(&sam, [deposited(5, 105)])
        // Sequence numbers never change: the deposit after the rewrite is the fourth event.
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    row("Account/sam-1:3", "sam-1", MovementKind::Deposit, 100),
                    row("Account/sam-1:4", "sam-1", MovementKind::Deposit, 5),
                ]
        })
        .check();
}

#[test]
fn a_rewrite_that_breaks_an_invariant_fails_the_story_and_changes_nothing() {
    let sam = Account::at("sam-1");
    let failed = story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .rewrite(
            &sam,
            RestateBalances {
                balance_after: Int::new(-1),
            },
        )
        .outcome()
        .expect_err("the rewrite is refused");
    assert_eq!(failed.step(), 2);
    assert_eq!(
        failed.reason(),
        "Rewrite: RestateBalances would leave Account/sam-1 breaking its invariant 'NeverOverdrawn'"
    );
    assert_eq!(
        failed.to_string(),
        [
            "Rewrite: RestateBalances would leave Account/sam-1 breaking its invariant 'NeverOverdrawn'",
            "",
            "  ✓ 1 Given      Account/sam-1: AccountOpened { owner: \"sam\", tax_id: <redacted> }, MoneyDeposited { amount: 10…",
            "  ✗ 2 Rewrite    Account/sam-1: RestateBalances { balance_after: -1 }",
            "  events so far",
            "    Account/sam-1: AccountOpened → MoneyDeposited",
        ]
        .join("\n")
    );
}

#[test]
fn deleting_an_account_removes_it_from_every_view_and_projection() {
    let sam = Account::at("sam-1");
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(&sam, [opened("sam"), deposited(100, 100)])
        .rewrite(&sam, DeleteAccount)
        .state(&sam, AccountState::default())
        .view_none::<AccountSummary>("sam-1")
        .view_none::<AccountHolder>("sam-1")
        .streamed_nothing::<AccountCard>("sam-1")
        // Its id is never reused for another history: it starts from nothing,
        // at the version it had.
        .when(deposit("sam-1", 5))
        .then(&sam, [deposited(5, 5)])
        .resource::<LedgerStore>(|ledger| {
            ledger.rows() == vec![row("Account/sam-1:3", "sam-1", MovementKind::Deposit, 5)]
        })
        .check();
}

/// Every deposit, in a store nobody reads, with no rewrite handler.
#[derive(Default)]
struct Deposits;

impl Projection for Deposits {
    const NAME: &'static str = "Deposits";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>();
    }
}

impl Projects<Account> for Deposits {
    const ON: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited];

    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

/// Every deposit and every flag, with no rewrite handler.
#[derive(Default)]
struct Movements;

impl Projection for Movements {
    const NAME: &'static str = "Movements";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>();
    }
}

impl Projects<Account> for Movements {
    const ON: Variants<AccountEvent> =
        variants![AccountEvent::MoneyDeposited, AccountEvent::AccountFlagged];

    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

/// A model of accounts, their rewrites, and `P`.
fn accounts_with<P: Projection + Default>() -> Model {
    Model::builder("Accounts")
        .aggregate::<Account>()
        .projection::<P>()
        .rewrite::<ClearFlags>()
        .rewrite::<ForgetOwner>()
        .build()
        .expect("a model")
}

// Rewrite.test.ts, "fails to build when a projection a rewrite reaches has
// no rewrite handler": a rewrite reaches a projection given a variant it
// changes, so the model is refused as a run builds its handlers, whatever
// the story runs, and names only the rewrites that reach it.
#[test]
fn a_projection_a_rewrite_reaches_without_a_rewrite_handler_refuses_the_story() {
    let sam = Account::at("sam-1");
    let failed = Story::new(accounts_with::<Movements>())
        .scenario()
        .given(&sam, [opened("kim")])
        .outcome()
        .expect_err("the projection cannot follow the rewrite");
    assert_eq!(failed.step(), 0);
    assert_eq!(
        failed.reason(),
        "the model Accounts is not well defined:\n  - ClearFlags changes events Movements is given, and Movements has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
    );
}

#[test]
fn a_projection_given_none_of_the_variants_a_rewrite_changes_need_not_follow_it() {
    let sam = Account::at("sam-1");
    Story::new(accounts_with::<Deposits>())
        .scenario()
        .given(
            &sam,
            [
                opened("sam"),
                deposited(100, 100),
                AccountEvent::AccountFlagged { risk: 1.into() },
            ],
        )
        .rewrite(
            &sam,
            ForgetOwner {
                owner: "sam".into(),
            },
        )
        .rewrite(&sam, ClearFlags)
        .state_is(&sam, |account| {
            account.owner == Some(Str::default()) && !account.flagged
        })
        .check();
}

/// Follows a rewrite into a stream it does not write.
#[derive(Default)]
struct Misfiled;

impl Projection for Misfiled {
    const NAME: &'static str = "Misfiled";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().rewrites::<Account>();
    }
}

impl Projects<Account> for Misfiled {
    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

impl Rewrites<Account> for Misfiled {
    fn rewrite(
        &self,
        _: &Rewritten<'_, Account>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace::<AccountCard>([]);
        Ok(())
    }
}

#[test]
fn a_rewrite_handler_replaces_only_in_a_stream_it_writes() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .projection::<Misfiled>()
        .projection::<AccountCards>()
        .stream::<AccountCard>()
        .rewrite::<ClearFlags>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new(model)
        .scenario()
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::AccountFlagged { risk: 1.into() },
            ],
        )
        .rewrite(&sam, ClearFlags)
        .outcome()
        .expect_err("the projection does not write the stream");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: projection Misfiled ← rewritten AccountFlagged (Account/sam-1#2) died: Only the projection that lists AccountCard in `writes` may append to it, with the input it is handling"
    );
}

#[test]
fn a_rewrite_the_model_does_not_list_fails_the_story() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new(model)
        .scenario()
        .given(&sam, [opened("sam")])
        .rewrite(&sam, forget_sam())
        .outcome()
        .expect_err("the rewrite is not listed");
    assert_eq!(
        failed.reason(),
        "Rewrite: DefinitionError: the model Accounts does not list the rewrite ForgetOwner of Account"
    );
}

/// Forgets an owner on each account they opened, from a saga's steps.
#[derive(Default)]
struct Erase;

impl Saga for Erase {
    const NAME: &'static str = "Erase";
    type Input = Vec<String>;
    /// How many events it changed.
    type Output = u64;
    type Rejection = Never;

    async fn run(&self, cx: Effects, owner: String, accounts: Vec<String>) -> Result<u64, Never> {
        let mut changed = 0;
        for account in accounts {
            let receipt = cx
                .rewrite(
                    &Account::at(account),
                    ForgetOwner {
                        owner: owner.as_str().into(),
                    },
                )
                .await
                .expect("forgetting a name breaks no invariant");
            changed += receipt.changed;
        }
        Ok(changed)
    }
}

#[test]
fn a_saga_rewrites_and_every_view_has_followed_when_the_step_returns() {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .view::<AccountHolder>()
        .rewrite::<ForgetOwner>()
        .saga::<Erase>()
        .build()
        .expect("a model");
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    Story::new(model)
        .scenario()
        .given(&a1, [opened("sam")])
        .given(&a2, [opened("sam"), deposited(5, 5)])
        .start::<Erase>("sam", vec!["a-1".to_string(), "a-2".to_string()])
        .saga::<Erase>("sam", SagaStatus::Completed(2))
        .view_is::<AccountHolder>("a-2", |holder| holder.owner == Some("".into()))
        .check();
}

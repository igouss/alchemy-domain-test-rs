//! Rewrites (upstream's Rewrite.test.ts): kept, replaced or removed events refold the state and
//! reach every view and projection that read them; one that breaks an invariant is refused.

use super::{forget_sam, in_memory, opened};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use bank_domain::*;

/// Upstream: Rewrite.test.ts "a rewrite and a compaction are steps"
#[test]
#[story]
fn a_rewrite_and_a_compaction_are_steps() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, forget_sam())
        .state_is(&sam, |account| account.as_open().is_some_and(|open| open.owner == ""))
        .view(
            AccountHolder,
            "sam-1",
            Holder { owner: Some(Str::default()), balance: 100, folded: 2 },
        )
        // What `given` recorded stays seen: a `then` sees only what commits later.
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 105 }])
        .compact(&sam, BringForward)
        .then(
            &sam,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "",
                    balance: 105,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
                }),
            }],
        )
        .state_is(&sam, |account| account.balance() == 105)
        .check_on(&in_memory());
}

#[test]
#[story]
fn an_event_no_then_saw_before_a_rewrite_step_is_still_new_after_it() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&sam, [opened("sam")])
        .when(DepositMoney { account_id: "sam-1", amount: 100 })
        .rewrite(&sam, forget_sam())
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_projection_follows_a_rewrite_of_what_its_view_read() {
    let sam = Account::at("sam-1");
    // The card carried the name: the deposit itself is unchanged, but what
    // the summary read when the card was appended is not.
    Story::new()
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, forget_sam())
        .streamed_nothing(AccountCard, "sam-1")
        .check_on(&in_memory());
    Story::new()
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .streamed(
            AccountCard,
            "sam-1",
            [CardEvent::CardChanged {
                customer_id: "sam",
                owner: "sam",
                balance: 100,
                frozen: false,
            }],
        )
        .check_on(&in_memory());
}

// A card is numbered by its input's position: a restated card by the row the
// rewrite added to the key's input log (InMemory.ts `reviseIntake`), after
// the two deposits; the deposit after it is the next row.
#[test]
#[story]
fn a_projection_replaces_the_entries_it_appended_and_they_keep_their_seq() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
            ],
        )
        .rewrite(&sam, RestateBalances { balance_after: 7 })
        .streamed(
            BalanceCard,
            "sam-1",
            [
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 3 },
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 4 },
            ],
        )
        .state_is(&sam, |account| account.balance() == 7)
        .view_is(AccountSummary, "sam-1", |summary| summary.balance == 7 && summary.movements == 2)
        .when(DepositMoney { account_id: "sam-1", amount: 1 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 1, balance_after: 8 }])
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 8, movements: 5 }],
        )
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    LedgerRow {
                        id: "Account/sam-1:2",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 100,
                    },
                    LedgerRow {
                        id: "Account/sam-1:3",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 50,
                    },
                    LedgerRow {
                        id: "Account/sam-1:4",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 1,
                    },
                ]
        })
        .check_on(&InMemory::new(bank()).stub::<Score>());
}

#[test]
#[story]
fn a_removed_event_leaves_a_gap_and_the_instance_keeps_its_version() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::AccountFrozen {
                    reason: "fraud risk 0.9",
                    by: CurrentActor::System("FraudReview"),
                },
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
            ],
        )
        .rewrite(&sam, ClearFreezes)
        .state_is(&sam, |account| {
            account.as_open().is_some_and(|open| open.frozen.is_none() && open.balance == 100)
        })
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 105 }])
        // Sequence numbers never change: the deposit after the rewrite is the fourth event.
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    LedgerRow {
                        id: "Account/sam-1:3",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 100,
                    },
                    LedgerRow {
                        id: "Account/sam-1:4",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 5,
                    },
                ]
        })
        .check_on(&InMemory::new(bank()).stub::<Score>());
}

/// Upstream: Rewrite.test.ts "a rewrite that breaks an invariant fails the story"
#[test]
#[story]
fn a_rewrite_that_breaks_an_invariant_fails_the_story() {
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, RestateBalances { balance_after: -1 })
        .outcome_on(&in_memory())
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
            "  ✓ 1 Given      Account/sam-1: AccountOpened { customer_id: \"sam\", owner: \"sam\", tax_id: <redacted> }, MoneyDe…",
            "  ✗ 2 Rewrite    Account/sam-1: RestateBalances { balance_after: -1 }",
            "  events so far",
            "    Account/sam-1: AccountOpened → MoneyDeposited",
        ]
        .join("\n")
    );
}

#[test]
#[story]
fn deleting_an_account_removes_it_from_every_view_and_projection() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .rewrite(&sam, DeleteAccount)
        .state(&sam, AccountState::default())
        .view_none(AccountSummary, "sam-1")
        .view_none(AccountHolder, "sam-1")
        .streamed_nothing(AccountCard, "sam-1")
        // Its id is never reused for another history: it starts from nothing,
        // at the version it had.
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "sam-1", owner: "sam", tax_id: "tax-sam" })
        .when(DepositMoney { account_id: "sam-1", amount: 5 })
        .then(&sam, [opened("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![LedgerRow {
                    id: "Account/sam-1:4",
                    account: "sam-1",
                    kind: MovementKind::Deposit,
                    amount: 5,
                }]
        })
        .check_on(&InMemory::new(bank()).stub::<Score>());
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

/// Every deposit and every freeze, with no rewrite handler.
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
        variants![AccountEvent::MoneyDeposited, AccountEvent::AccountFrozen];

    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

/// A model of accounts, their rewrites, and `P`.
fn accounts_with<P: Projection + Default>() -> Model {
    Model::builder("Accounts")
        .aggregate(Account)
        .projection(|_| P::default())
        .rewrite::<ClearFreezes>()
        .rewrite::<ForgetOwner>()
        .build()
        .expect("a model")
}

// A rewrite reaches a projection given a variant it changes: the model is
// refused as a run builds its handlers, whatever the story runs, naming only
// the rewrites that reach it.
#[test]
#[story]
fn a_projection_a_rewrite_reaches_without_a_rewrite_handler_refuses_the_story() {
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(&sam, [opened("kim")])
        .outcome_on(&InMemory::new(accounts_with::<Movements>()))
        .expect_err("the projection cannot follow the rewrite");
    assert_eq!(failed.step(), 0);
    assert_eq!(
        failed.reason(),
        "the model Accounts is not well defined:\n  - ClearFreezes changes events Movements is given, and Movements has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
    );
}

#[test]
#[story]
fn a_projection_given_none_of_the_variants_a_rewrite_changes_need_not_follow_it() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::AccountFrozen { reason: "kyc", by: CurrentActor::Agent("support-7") },
            ],
        )
        .rewrite(&sam, ForgetOwner { customer_id: "sam" })
        .rewrite(&sam, ClearFreezes)
        .state_is(&sam, |account| {
            account.as_open().is_some_and(|open| open.owner == "" && open.frozen.is_none())
        })
        .check_on(&InMemory::new(accounts_with::<Deposits>()));
}

/// Follows a rewrite into a stream it does not write.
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
        entries.replace(AccountCard, []);
        Ok(())
    }
}

#[test]
#[story]
fn a_rewrite_handler_replaces_only_in_a_stream_it_writes() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .guarded_view(AccountSummary, |_| AccountSummary)
        .projection(|_| Misfiled)
        .projection(|_| AccountCards)
        .guarded_stream(AccountCard, |_| AccountCard)
        .rewrite::<ClearFreezes>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(
            &sam,
            [
                opened("sam"),
                AccountEvent::AccountFrozen { reason: "kyc", by: CurrentActor::Agent("support-7") },
            ],
        )
        .rewrite(&sam, ClearFreezes)
        .outcome_on(&InMemory::new(model))
        .expect_err("the projection does not write the stream");
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: projection Misfiled ← rewritten AccountFrozen (Account/sam-1#2) died: Only the projection that lists AccountCard in `writes` may append to it, with the input it is handling"
    );
}

#[test]
#[story]
fn a_rewrite_the_model_does_not_list_fails_the_story() {
    let model = Model::builder("Accounts").aggregate(Account).build().expect("a model");
    let sam = Account::at("sam-1");
    let failed = Story::new()
        .given(&sam, [opened("sam")])
        .rewrite(&sam, forget_sam())
        .outcome_on(&InMemory::new(model))
        .expect_err("the rewrite is not listed");
    assert_eq!(
        failed.reason(),
        "Rewrite: DefinitionError: the model Accounts does not list the rewrite ForgetOwner of Account"
    );
}

/// Forgets a customer's name on each account they opened, from a saga's steps.
struct Erase;

impl Saga for Erase {
    const NAME: &'static str = "Erase";
    type Input = Vec<String>;
    /// How many events it changed.
    type Output = u64;
    type Rejection = Never;
}

impl Executes<Erase> for Erase {
    async fn run(
        &self,
        cx: Effects,
        customer_id: String,
        accounts: Vec<String>,
    ) -> Result<u64, Never> {
        let mut changed = 0;
        for account in accounts {
            let receipt = cx
                .rewrite(
                    &Account::at(account),
                    ForgetOwner { customer_id: customer_id.as_str().into() },
                )
                .await
                .expect("forgetting a name breaks no invariant");
            changed += receipt.changed;
        }
        Ok(changed)
    }
}

#[test]
#[story]
fn a_saga_rewrites_and_every_view_has_followed_when_the_step_returns() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .view(AccountHolder)
        .rewrite::<ForgetOwner>()
        .saga(Erase, |_| Erase)
        .build()
        .expect("a model");
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    Story::new()
        .given(&a1, [opened("sam")])
        .given(&a2, [opened("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
        .start(Erase, "sam", vec!["a-1".to_string(), "a-2".to_string()])
        .saga(Erase, "sam", SagaStatus::Completed(2))
        .view_is(AccountHolder, "a-2", |holder| holder.owner == Some(Str::default()))
        .check_on(&InMemory::new(model));
}

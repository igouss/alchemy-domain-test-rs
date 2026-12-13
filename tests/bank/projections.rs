//! Projections and streams (upstream's Projection.test.ts): a projection writes a store it owns,
//! routed to keys, and appends to a stream once per input, which `streamed` reads.

use super::in_memory;
use crate::opened::opened_by;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::verify::RuleId;
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{
    Aggregate, Defect, Fold, InMemory, Model, Story, Str, Verify, act, rule, story,
};
use bank_domain::*;

/// Upstream: Projection.test.ts "routes inputs to keys and writes a store you own"
#[test]
#[story]
fn routes_inputs_to_keys_and_writes_a_store_you_own() {
    let sam = Account::at("sam-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&sam, [opened_by("sam")])
        .when(DepositMoney { account_id: "sam-1", amount: 50 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .given(
            &Transfer::at("t-1"),
            [TransferEvent::Requested {
                from: "sam-1",
                to: "kim-1",
                amount: 20,
                requested_by: CurrentActor::Customer("sam"),
                needs_approval: false,
            }],
        )
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    LedgerRow {
                        id: "Account/sam-1:2",
                        account: "sam-1",
                        kind: MovementKind::Deposit,
                        amount: 50,
                    },
                    LedgerRow {
                        id: "Transfer/t-1:1:in",
                        account: "kim-1",
                        kind: MovementKind::TransferIn,
                        amount: 20,
                    },
                    LedgerRow {
                        id: "Transfer/t-1:1:out",
                        account: "sam-1",
                        kind: MovementKind::TransferOut,
                        amount: 20,
                    },
                ]
        })
        .check_on(&InMemory::new(bank().unwrap()).stub::<Score>());
}

/// Upstream: Projection.test.ts "history reaches projections"
#[test]
#[story]
fn history_reaches_projections() {
    Story::new()
        .given(
            &Account::at("sam-1"),
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
        )
        .resource::<LedgerStore>(|ledger| {
            ledger.for_account(&Str::new("sam-1"))
                == vec![LedgerRow {
                    id: "Account/sam-1:2",
                    account: "sam-1",
                    kind: MovementKind::Deposit,
                    amount: 5,
                }]
        })
        .check_on(&InMemory::new(bank().unwrap()));
}

/// Upstream: Projection.test.ts "appends to a stream, once per input"
#[test]
#[story]
fn appends_to_a_stream_once_per_input() {
    let sam = Account::at("sam-1");
    let kim = Account::at("kim-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(&sam, [opened_by("sam")])
        .given(&kim, [opened_by("kim")])
        .when(DepositMoney { account_id: "sam-1", amount: 50 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 50, movements: 1 }],
        )
        .when(DepositMoney { account_id: "sam-1", amount: 25 })
        .then(&sam, [AccountEvent::MoneyDeposited { amount: 25, balance_after: 75 }])
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 75, movements: 2 }],
        )
        .when(DepositMoney { account_id: "kim-1", amount: 1 })
        .then(&kim, [AccountEvent::MoneyDeposited { amount: 1, balance_after: 1 }])
        .streamed_nothing(BalanceCard, "sam-1")
        .streamed(
            BalanceCard,
            "kim-1",
            [BalanceCardEvent::BalanceChanged { balance: 1, movements: 1 }],
        )
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "the `AccountCards` projection appends a card on every balance change"
#[test]
#[story]
fn the_account_cards_projection_appends_a_card_on_every_balance_change() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 10_000, balance_after: 10_000 },
            ],
        )
        .streamed(
            AccountCard,
            "a-1",
            [CardEvent::CardChanged {
                customer_id: "sam",
                owner: "sam",
                balance: 10_000,
                frozen: false,
            }],
        )
        .provide(CurrentActor::Customer("sam"))
        .when(WithdrawMoney { account_id: "a-1", amount: 2_500 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2_500, balance_after: 7_500 }])
        .streamed(
            AccountCard,
            "a-1",
            [CardEvent::CardChanged {
                customer_id: "sam",
                owner: "sam",
                balance: 7_500,
                frozen: false,
            }],
        )
        .check_on(&in_memory());
}

#[test]
#[story]
fn streamed_reads_from_where_the_last_step_left_off() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 },
                AccountEvent::MoneyDeposited { amount: 5, balance_after: 10 },
            ],
        )
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 5, movements: 1 }],
        )
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 10, movements: 2 }],
        )
        .streamed_nothing(BalanceCard, "sam-1")
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_rule_reads_a_stream() {
    let model = Model::builder("Cards")
        .aggregate(Account)
        .projection(|_| BalanceCards)
        .stream(BalanceCard)
        .invariant(
            "ACardPerMovement",
            rule!(|bank| {
                bank.instances(Account).all(|(account, state)| {
                    let cards = bank.entries(BalanceCard, account.id());
                    cards.last().map(|entry| &entry.event)
                        == (state.balance() > 0).then_some(&BalanceCardEvent::BalanceChanged {
                            balance: state.balance(),
                            movements: u32::try_from(cards.len()).unwrap_or(u32::MAX),
                        })
                })
            }),
        )
        .build()
        .unwrap();
    Story::new()
        .given(
            &Account::at("a-1"),
            [opened_by("ann"), AccountEvent::MoneyDeposited { amount: 7, balance_after: 7 }],
        )
        .streamed(
            BalanceCard,
            "a-1",
            [BalanceCardEvent::BalanceChanged { balance: 7, movements: 1 }],
        )
        .check_on(&InMemory::new(model));
}

/// A model's rule reads every event the instances of an aggregate hold.
#[test]
#[story]
fn a_rule_reads_the_events_an_aggregate_holds() {
    let model = Model::builder("Deposits")
        .aggregate(Account)
        .invariant(
            "AtMostTwoDeposits",
            rule!(|bank| {
                let deposits = bank
                    .events(Account)
                    .filter(|(_, event)| matches!(event, AccountEvent::MoneyDeposited { .. }));
                deposits.count() <= 2
            }),
        )
        .build()
        .unwrap();
    let not = Verify::new(&InMemory::new(model))
        .provide(CurrentActor::Customer("sam"))
        .commands([
            act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }),
            act(OpenAccount { account_id: "a-2", owner: "sam", tax_id: "tax-sam" }),
            act(DepositMoney { account_id: "a-1", amount: 5 }),
            act(DepositMoney { account_id: "a-2", amount: 5 }),
        ])
        .depth(5)
        .run()
        .expect_err("a third deposit breaks it");
    let rule = not
        .report()
        .rule(&RuleId::new("Deposits", "AtMostTwoDeposits"))
        .unwrap_or_else(|| panic!("{not}"));
    let deposits = (rule.breach().map(|breach| breach.sequence().steps()).into_iter().flatten())
        .filter_map(ScriptStep::command)
        .filter(|command| command.starts_with("DepositMoney"))
        .count();
    assert_eq!(deposits, 3, "{not}");
}

#[test]
#[story]
fn a_stream_step_shows_what_it_expected_and_what_was_appended() {
    let sam = Account::at("sam-1");
    let failure = Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
        )
        .streamed(
            BalanceCard,
            "sam-1",
            [BalanceCardEvent::BalanceChanged { balance: 6, movements: 1 }],
        )
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(failure.step(), 2);
    assert_eq!(
        failure.reason(),
        "Streamed: on BalanceCard/sam-1\n  expected [BalanceChanged { balance: 6, movements: 1 }]\n  actual   [BalanceChanged { balance: 5, movements: 1 }]"
    );
    assert_eq!(
        failure.steps()[1].summary,
        "BalanceCard/sam-1: BalanceChanged { balance: 6, movements: 1 }"
    );

    let failure = Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
        )
        .streamed_nothing(BalanceCard, "sam-1")
        .outcome_on(&in_memory())
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "Streamed: expected nothing new on BalanceCard/sam-1, got [BalanceChanged { balance: 5, movements: 1 }]"
    );
    assert_eq!(failure.steps()[1].summary, "BalanceCard/sam-1: nothing new");
}

// ---------------------------------------------------------------- a projection fed by a view

/// What `LargeMovementLog` wrote: the input's stream, position, command id and the view's count.
#[derive(Default)]
struct LogRows(std::cell::RefCell<Vec<(String, u64, String, u32)>>);

/// One row per large movement, read from `LargeMovements`' emitted events
/// and its state: a projection over a view.
#[derive(Projection)]
#[projection(sources(Emitted<LargeMovements>))]
struct LargeMovementLog {
    rows: std::rc::Rc<LogRows>,
}

impl Projects<Emitted<LargeMovements>> for LargeMovementLog {
    fn project(
        &self,
        input: &Fold<'_, Emitted<LargeMovements>>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        self.rows.0.borrow_mut().push((
            input.envelope.stream.to_string(),
            input.position,
            input.envelope.command_id.to_string(),
            input.state.large,
        ));
        Ok(())
    }
}

#[test]
#[story]
fn a_projection_over_a_view_gets_its_events_and_state() {
    let model = Model::builder("Watch")
        .aggregate(Account)
        .view(LargeMovements)
        .projection(|resources| LargeMovementLog { rows: resources.shared() })
        .build()
        .unwrap();
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [opened_by("ann"), AccountEvent::MoneyDeposited { amount: 2000, balance_after: 2000 }],
        )
        .when(DepositMoney { account_id: "a-1", amount: 5000 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 5000, balance_after: 7000 }])
        .resource::<LogRows>(|rows| {
            *rows.0.borrow()
                == [
                    ("LargeMovements/a-1".to_string(), 1, "given".to_string(), 1),
                    ("LargeMovements/a-1".to_string(), 2, "story:3".to_string(), 2),
                ]
        })
        .check_on(&InMemory::new(model));
}

/// Each `LargeMovements` emission the projection was given: its view key, its
/// number there, and its position on the one key it goes to.
#[derive(Default)]
struct Emissions(std::cell::RefCell<Vec<(String, u64, u64)>>);

/// Every account's large movements, on one key.
#[derive(Projection)]
#[projection(sources(Emitted<LargeMovements>))]
struct AllLargeMovements {
    emissions: std::rc::Rc<Emissions>,
}

impl Projects<Emitted<LargeMovements>> for AllLargeMovements {
    fn keys(_: &Ref<Emitted<LargeMovements>>, _: &MovementEvent, _: &Movements) -> Vec<To> {
        vec![To::key("all")]
    }

    fn project(
        &self,
        input: &Fold<'_, Emitted<LargeMovements>>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        self.emissions.0.borrow_mut().push((
            input.envelope.stream.to_string(),
            input.envelope.seq,
            input.position,
        ));
        Ok(())
    }
}

#[test]
#[story]
fn a_views_event_carries_its_number_among_its_keys_emissions() {
    let model = Model::builder("Watch")
        .aggregate(Account)
        .view(LargeMovements)
        .projection(|resources| AllLargeMovements { emissions: resources.shared() })
        .build()
        .unwrap();
    Story::new()
        .given(
            &Account::at("a-1"),
            [
                opened_by("ann"),
                AccountEvent::MoneyDeposited { amount: 2000, balance_after: 2000 },
                AccountEvent::MoneyDeposited { amount: 3000, balance_after: 5000 },
            ],
        )
        .given(
            &Account::at("a-2"),
            [opened_by("bob"), AccountEvent::MoneyDeposited { amount: 4000, balance_after: 4000 }],
        )
        .resource::<Emissions>(|emissions| {
            *emissions.0.borrow()
                == [
                    ("LargeMovements/a-1".to_string(), 1, 1),
                    ("LargeMovements/a-1".to_string(), 2, 2),
                    ("LargeMovements/a-2".to_string(), 1, 3),
                ]
        })
        .check_on(&InMemory::new(model));
}

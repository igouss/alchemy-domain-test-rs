//! Projections and streams (upstream's Projection.test.ts): a projection writes a store it owns,
//! routed to keys, and appends to a stream once per input, which `streamed` reads.

use super::{in_memory, opened_by};
use alchemy_domain_test::dynamic::Origin;
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};
use alchemy_domain_test::story::ScriptStep;
use alchemy_domain_test::verify::RuleId;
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
            [TransferEvent::TransferRequested {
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
        .check_on(&InMemory::new(bank()).stub::<Score>());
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
        .check_on(&InMemory::new(bank()));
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
        .invariant("ACardPerMovement", |bank| {
            bank.instances(Account).all(|(account, state)| {
                let cards = bank.entries(BalanceCard, account.id());
                cards.last().map(|entry| &entry.event)
                    == (state.balance() > 0).then_some(&BalanceCardEvent::BalanceChanged {
                        balance: state.balance(),
                        movements: u32::try_from(cards.len()).unwrap_or(u32::MAX),
                    })
            })
        })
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
        .invariant("AtMostTwoDeposits", |bank| {
            let deposits = bank
                .events(Account)
                .filter(|(_, event)| matches!(event, AccountEvent::MoneyDeposited { .. }));
            deposits.count() <= 2
        })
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
    let rule = (not.report.rules.iter())
        .find(|rule| rule.id == RuleId::new("Deposits", "AtMostTwoDeposits"))
        .unwrap_or_else(|| panic!("{not}"));
    let deposits = (rule.story.iter().flatten())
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
struct LargeMovementLog {
    rows: std::rc::Rc<LogRows>,
}

impl Projection for LargeMovementLog {
    const NAME: &'static str = "LargeMovementLog";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Emitted<LargeMovements>>();
    }
}

impl Projects<Emitted<LargeMovements>> for LargeMovementLog {
    fn project(
        &self,
        input: &Input<'_, Emitted<LargeMovements>>,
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

// ---------------------------------------------------------------- failures

struct Broken;
impl Projection for Broken {
    const NAME: &'static str = "Broken";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>();
    }
}
impl Projects<Account> for Broken {
    fn project(
        &self,
        input: &Input<'_, Account>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        match input.event {
            AccountEvent::MoneyDeposited { amount, .. } if *amount == 13 => {
                Err("the store is down".into())
            }
            AccountEvent::MoneyDeposited { .. } => {
                // A stream it does not list in its writes.
                appends.append(
                    AccountCard,
                    CardEvent::CardChanged {
                        customer_id: "ann".into(),
                        owner: "ann".into(),
                        balance: Int::new(0),
                        frozen: false,
                    },
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[test]
#[story]
fn a_failing_projection_fails_the_story() {
    let model = || {
        Model::builder("Broken")
            .aggregate(Account)
            .guarded_view(AccountSummary, |_| AccountSummary)
            .projection(|_| Broken)
            .projection(|_| AccountCards)
            .guarded_stream(AccountCard, |_| AccountCard)
            .build()
            .unwrap()
    };
    let a1 = Account::at("a-1");
    let failure = Story::new()
        .given(
            &a1,
            [opened_by("ann"), AccountEvent::MoneyDeposited { amount: 13, balance_after: 13 }],
        )
        .outcome_on(&InMemory::new(model()))
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "a policy or projection failed: projection Broken ← MoneyDeposited (Account/a-1#2) died: the store is down"
    );
    let failure = Story::new()
        .given(
            &a1,
            [opened_by("ann"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
        )
        .outcome_on(&InMemory::new(model()))
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "a policy or projection failed: projection Broken ← MoneyDeposited (Account/a-1#2) died: Only the projection that lists AccountCard in `writes` may append to it, with the input it is handling"
    );
}

struct AlsoCards;
impl Projection for AlsoCards {
    const NAME: &'static str = "AlsoCards";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().from::<Account>().from::<Transfer>().writes::<AccountCard>();
    }
}
impl Projects<Account> for AlsoCards {
    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}
impl Projects<Transfer> for AlsoCards {
    fn project(&self, _: &Input<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

struct Nowhere;
impl Projection for Nowhere {
    const NAME: &'static str = "Nowhere";
    fn sources(_: &mut ProjectionSources<Self>) {}
}

#[test]
#[story]
fn refuses_a_model_whose_projections_and_streams_are_not_well_defined() {
    let error = Model::builder("Broken")
        .aggregate(Account)
        .guarded_view(AccountSummary, |_| AccountSummary)
        .projection(|_| AccountCards)
        .projection(|_| AlsoCards)
        .projection(|_| Nowhere)
        .guarded_stream(AccountCard, |_| AccountCard)
        .guarded_stream(AccountCard, |_| AccountCard)
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![
            DefinitionProblem::SourceTwice {
                consumer: Consumer::Projection("AlsoCards"),
                origin: Origin::Aggregate("Account"),
            },
            DefinitionProblem::NoSources { consumer: Consumer::Projection("Nowhere") },
            DefinitionProblem::Duplicate { kind: BlockKind::Stream, name: "AccountCard" },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Projection("AlsoCards"),
                missing: MissingSource::NoAggregate("Transfer"),
            },
            DefinitionProblem::TwoWriters {
                stream: "AccountCard",
                first: "AccountCards",
                second: "AlsoCards",
            },
        ]
    );
    let error = Model::builder("Unlisted")
        .aggregate(Account)
        .guarded_view(AccountSummary, |_| AccountSummary)
        .projection(|_| AccountCards)
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![DefinitionProblem::UnknownStream {
            projection: "AccountCards",
            stream: "AccountCard",
        }]
    );
}

/// Another type under the name of the model's `AccountCard` stream.
struct ForgedCard;

impl Stream for ForgedCard {
    const NAME: &'static str = "AccountCard";
    type Event = CardEvent;
    type Context = ();
    type Rejection = Never;
}

/// Writes `ForgedCard`.
struct Forger;

impl Projection for Forger {
    const NAME: &'static str = "Forger";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().writes::<ForgedCard>();
    }
}

impl Projects<Account> for Forger {
    fn project(&self, _: &Input<'_, Account>, appends: &mut StreamWrites) -> Result<(), Defect> {
        appends.append(
            ForgedCard,
            CardEvent::CardChanged {
                customer_id: "ann".into(),
                owner: "ann".into(),
                balance: Int::new(0),
                frozen: false,
            },
        );
        Ok(())
    }
}

#[test]
#[story]
fn a_projection_writes_the_type_the_model_lists_under_a_streams_name() {
    let error = Model::builder("Forged")
        .aggregate(Account)
        .projection(|_| Forger)
        .guarded_stream(AccountCard, |_| AccountCard)
        .build()
        .expect_err("the projection writes another type");
    assert_eq!(
        error.problems,
        vec![DefinitionProblem::ForeignStream { projection: "Forger", stream: "AccountCard" }]
    );
}

#[test]
#[story]
fn a_streamed_step_names_a_stream_of_the_model() {
    let failure = Story::new()
        .streamed_nothing(AccountCard, "a-1")
        .outcome_on(&InMemory::new(Model::builder("Bare").aggregate(Account).build().unwrap()))
        .unwrap_err();
    assert_eq!(failure.reason(), "Streamed: AccountCard is not a stream of the model Bare");
}

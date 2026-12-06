//! Projections and streams: upstream's Projection.test.ts and Key.test.ts
//! stories. A projection consumes events into a store it owns, routed to keys,
//! one input at a time; history reaches it; a stream is a keyed log a
//! projection appends to, once per input, and `streamed` reads it.

use alchemy_domain_test::dynamic::Origin;
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};
use bank_domain::*;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}
fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}
fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}
fn card(balance: i64, movements: u32) -> CardEvent {
    CardEvent::BalanceChanged {
        balance: balance.into(),
        movements,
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
fn routes_inputs_to_keys_and_writes_a_store_you_own() {
    let sam = Account::at("sam-1");
    Story::new(bank())
        .stub::<Score>()
        .scenario()
        .given(&sam, [opened("sam")])
        .when(deposit("sam-1", 50))
        .then(&sam, [deposited(50, 50)])
        .given(
            &Transfer::at("t-1"),
            [TransferEvent::TransferRequested {
                from: "sam-1".into(),
                to: "kim-1".into(),
                amount: 20.into(),
            }],
        )
        .resource::<LedgerStore>(|ledger| {
            ledger.rows()
                == vec![
                    row("Account/sam-1:2", "sam-1", MovementKind::Deposit, 50),
                    row("Transfer/t-1:1:in", "kim-1", MovementKind::TransferIn, 20),
                    row("Transfer/t-1:1:out", "sam-1", MovementKind::TransferOut, 20),
                ]
        })
        .check();
}

#[test]
fn history_reaches_projections() {
    Story::new(bank())
        .scenario()
        .given(&Account::at("sam-1"), [opened("sam"), deposited(5, 5)])
        .resource::<LedgerStore>(|ledger| {
            ledger.for_account(&"sam-1".into())
                == vec![row("Account/sam-1:2", "sam-1", MovementKind::Deposit, 5)]
        })
        .check();
}

#[test]
fn appends_to_a_stream_once_per_input() {
    let sam = Account::at("sam-1");
    let kim = Account::at("kim-1");
    story()
        .scenario()
        .given(&sam, [opened("sam")])
        .given(&kim, [opened("kim")])
        .when(deposit("sam-1", 50))
        .then(&sam, [deposited(50, 50)])
        .streamed::<AccountCard, _>("sam-1", [card(50, 1)])
        .when(deposit("sam-1", 25))
        .then(&sam, [deposited(25, 75)])
        .streamed::<AccountCard, _>("sam-1", [card(75, 2)])
        .when(deposit("kim-1", 1))
        .then(&kim, [deposited(1, 1)])
        .streamed_nothing::<AccountCard>("sam-1")
        .streamed::<AccountCard, _>("kim-1", [card(1, 1)])
        .check();
}

#[test]
fn streamed_reads_from_where_the_last_step_left_off() {
    let sam = Account::at("sam-1");
    story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(5, 5), deposited(5, 10)])
        .streamed::<AccountCard, _>("sam-1", [card(5, 1)])
        .streamed::<AccountCard, _>("sam-1", [card(10, 2)])
        .streamed_nothing::<AccountCard>("sam-1")
        .check();
}

#[test]
fn a_rule_reads_a_stream() {
    let model = Model::builder("Cards")
        .aggregate::<Account>()
        .projection::<AccountCards>()
        .stream::<AccountCard>()
        .invariant("ACardPerMovement", |bank| {
            bank.instances::<Account>().all(|(account, state)| {
                let cards = bank.entries::<AccountCard>(account.id());
                cards.last().map(|entry| &entry.event)
                    == (state.balance > 0).then_some(&CardEvent::BalanceChanged {
                        balance: state.balance,
                        movements: u32::try_from(cards.len()).unwrap_or(u32::MAX),
                    })
            })
        })
        .build()
        .unwrap();
    Story::new(model)
        .scenario()
        .given(&Account::at("a-1"), [opened("ann"), deposited(7, 7)])
        .streamed::<AccountCard, _>("a-1", [card(7, 1)])
        .check();
}

#[test]
fn a_stream_step_shows_what_it_expected_and_what_was_appended() {
    let sam = Account::at("sam-1");
    let failure = story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(5, 5)])
        .streamed::<AccountCard, _>("sam-1", [card(6, 1)])
        .outcome()
        .unwrap_err();
    assert_eq!(failure.step(), 2);
    assert_eq!(
        failure.reason(),
        "Streamed: on AccountCard/sam-1\n  expected [BalanceChanged { balance: 6, movements: 1 }]\n  actual   [BalanceChanged { balance: 5, movements: 1 }]"
    );
    assert_eq!(
        failure.steps()[1].summary,
        "AccountCard/sam-1: BalanceChanged { balance: 6, movements: 1 }"
    );

    let failure = story()
        .scenario()
        .given(&sam, [opened("sam"), deposited(5, 5)])
        .streamed_nothing::<AccountCard>("sam-1")
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "Streamed: expected nothing new on AccountCard/sam-1, got [BalanceChanged { balance: 5, movements: 1 }]"
    );
    assert_eq!(failure.steps()[1].summary, "AccountCard/sam-1: nothing new");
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
fn a_projection_over_a_view_gets_its_events_and_state() {
    let model = Model::builder("Watch")
        .aggregate::<Account>()
        .view::<LargeMovements>()
        .projection_with(|resources| LargeMovementLog {
            rows: resources.shared(),
        })
        .build()
        .unwrap();
    let a1 = Account::at("a-1");
    Story::new(model)
        .scenario()
        .given(&a1, [opened("ann"), deposited(2000, 2000)])
        .when(deposit("a-1", 5000))
        .then(&a1, [deposited(5000, 7000)])
        .resource::<LogRows>(|rows| {
            *rows.0.borrow()
                == [
                    ("LargeMovements/a-1".to_string(), 1, "given".to_string(), 1),
                    (
                        "LargeMovements/a-1".to_string(),
                        2,
                        "story:2".to_string(),
                        2,
                    ),
                ]
        })
        .check();
}

// ---------------------------------------------------------------- failures

#[derive(Default)]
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
                appends.append::<AccountCard>(card(0, 0));
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[test]
fn a_failing_projection_fails_the_story() {
    let model = || {
        Model::builder("Broken")
            .aggregate::<Account>()
            .projection::<Broken>()
            .projection::<AccountCards>()
            .stream::<AccountCard>()
            .build()
            .unwrap()
    };
    let a1 = Account::at("a-1");
    let failure = Story::new(model())
        .scenario()
        .given(&a1, [opened("ann"), deposited(13, 13)])
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "a policy or projection failed: projection Broken ← MoneyDeposited (Account/a-1#2) died: the store is down"
    );
    let failure = Story::new(model())
        .scenario()
        .given(&a1, [opened("ann"), deposited(5, 5)])
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "a policy or projection failed: projection Broken ← MoneyDeposited (Account/a-1#2) died: Only the projection that lists AccountCard in `writes` may append to it, with the input it is handling"
    );
}

#[derive(Default)]
struct AlsoCards;
impl Projection for AlsoCards {
    const NAME: &'static str = "AlsoCards";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .from::<Account>()
            .from::<Transfer>()
            .writes::<AccountCard>();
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

#[derive(Default)]
struct Nowhere;
impl Projection for Nowhere {
    const NAME: &'static str = "Nowhere";
    fn sources(_: &mut ProjectionSources<Self>) {}
}

#[test]
fn refuses_a_model_whose_projections_and_streams_are_not_well_defined() {
    let error = Model::builder("Broken")
        .aggregate::<Account>()
        .projection::<AccountCards>()
        .projection::<AlsoCards>()
        .projection::<Nowhere>()
        .stream::<AccountCard>()
        .stream::<AccountCard>()
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![
            DefinitionProblem::SourceTwice {
                consumer: Consumer::Projection("AlsoCards".into()),
                origin: Origin::Aggregate("Account".into()),
            },
            DefinitionProblem::NoSources {
                consumer: Consumer::Projection("Nowhere".into()),
            },
            DefinitionProblem::Duplicate {
                kind: BlockKind::Stream,
                name: "AccountCard".into(),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Projection("AlsoCards".into()),
                missing: MissingSource::NoAggregate("Transfer".into()),
            },
            DefinitionProblem::TwoWriters {
                stream: "AccountCard".into(),
                first: "AccountCards".into(),
                second: "AlsoCards".into(),
            },
        ]
    );
    let error = Model::builder("Unlisted")
        .aggregate::<Account>()
        .projection::<AccountCards>()
        .build()
        .err()
        .unwrap();
    assert_eq!(
        error.problems,
        vec![DefinitionProblem::UnknownStream {
            projection: "AccountCards".into(),
            stream: "AccountCard".into(),
        }]
    );
}

/// Another type under the name of the model's `AccountCard` stream.
struct ForgedCard;

impl Stream for ForgedCard {
    const NAME: &'static str = "AccountCard";
    type Event = CardEvent;
}

/// Writes `ForgedCard`.
#[derive(Default)]
struct Forger;

impl Projection for Forger {
    const NAME: &'static str = "Forger";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().writes::<ForgedCard>();
    }
}

impl Projects<Account> for Forger {
    fn project(&self, _: &Input<'_, Account>, appends: &mut StreamWrites) -> Result<(), Defect> {
        appends.append::<ForgedCard>(card(0, 0));
        Ok(())
    }
}

#[test]
fn a_projection_writes_the_type_the_model_lists_under_a_streams_name() {
    let error = Model::builder("Forged")
        .aggregate::<Account>()
        .projection::<Forger>()
        .stream::<AccountCard>()
        .build()
        .expect_err("the projection writes another type");
    assert_eq!(
        error.problems,
        vec![DefinitionProblem::ForeignStream {
            projection: "Forger".into(),
            stream: "AccountCard".into(),
        }]
    );
}

#[test]
fn a_streamed_step_names_a_stream_of_the_model() {
    let failure = Story::new(
        Model::builder("Bare")
            .aggregate::<Account>()
            .build()
            .unwrap(),
    )
    .scenario()
    .streamed_nothing::<AccountCard>("a-1")
    .outcome()
    .unwrap_err();
    assert_eq!(
        failure.reason(),
        "Streamed: AccountCard is not a stream of the model Bare"
    );
}

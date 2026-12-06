use alchemy_domain_test::dynamic::Origin;
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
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
fn large(amount: i64) -> MovementEvent {
    MovementEvent::LargeMovement {
        amount: amount.into(),
    }
}
fn requested(from: &str, to: &str, amount: i64) -> TransferEvent {
    TransferEvent::TransferRequested {
        from: from.into(),
        to: to.into(),
        amount: amount.into(),
    }
}

#[test]
fn a_view_emits_events_with_its_state() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [deposited(5000, 5000), deposited(10, 5010)])
        .when(deposit("a-1", 2000))
        .then(&a1, [deposited(2000, 7010)])
        .emitted::<LargeMovements, _>("a-1", [large(5000), large(2000)])
        .emitted_is::<LargeMovements>("a-1", |entries| {
            entries.iter().map(|e| e.state.large).eq([1, 2])
        })
        .emitted_nothing::<LargeMovements>("a-2")
        .view::<LargeMovements>("a-1", Movements { large: 2 })
        .check();
}

#[test]
fn a_stateless_view_folds_another_views_events_and_state() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .emitted_nothing::<RepeatedMovements>("a-1")
        .when(deposit("a-1", 1000))
        .then(&a1, [deposited(1000, 6000)])
        .emitted::<RepeatedMovements, _>("a-1", [RepeatEvent::RepeatedLargeMovements { count: 2 }])
        .view::<RepeatedMovements>("a-1", ())
        .check();
}

#[test]
fn a_policy_reacts_to_a_views_events_with_its_state() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(&a1, [deposited(1000, 1000), deposited(1000, 2000)])
        .when(deposit("a-1", 1000))
        .then(
            &a1,
            [
                deposited(1000, 3000),
                AccountEvent::AccountFlagged { risk: 60.into() },
            ],
        )
        .state_is(&a1, |account| account.flagged)
        .check();
}

#[test]
fn a_view_keys_events_by_its_sources_state() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    story()
        .scenario()
        .given(&a1, [deposited(1000, 1000), deposited(2000, 3000)])
        .given(&a2, [deposited(1500, 1500), deposited(10, 1510)])
        .view::<MovementTiers>("1", 2)
        .view::<MovementTiers>("2", 1)
        .view_none::<MovementTiers>("3")
        .check();
}

#[test]
fn history_reaches_views_but_never_their_policies() {
    let a1 = Account::at("a-1");
    story()
        .scenario()
        .given(
            &a1,
            [
                deposited(1000, 1000),
                deposited(1000, 2000),
                deposited(1000, 3000),
            ],
        )
        .emitted::<LargeMovements, _>("a-1", [large(1000), large(1000), large(1000)])
        .state_is(&a1, |account| !account.flagged)
        .check();
}

#[test]
fn routes_share_one_key_space() {
    let (t1, t2) = (Transfer::at("t-1"), Transfer::at("t-2"));
    story()
        .scenario()
        .given(&t1, [requested("a-1", "a-2", 300)])
        .view::<TransferParties>(
            "a-1",
            PartyTotals {
                out: 300.into(),
                r#in: 0.into(),
            },
        )
        .view::<TransferParties>(
            "a-2",
            PartyTotals {
                out: 0.into(),
                r#in: 300.into(),
            },
        )
        .emitted::<TransferParties, _>("a-1", [PartyEvent::PaysOut { amount: 300.into() }])
        .emitted::<TransferParties, _>("a-2", [PartyEvent::PaidIn { amount: 300.into() }])
        // Both routes reach one key: one after another, in the order given.
        .given(&t2, [requested("a-1", "a-1", 50)])
        .view::<TransferParties>(
            "a-1",
            PartyTotals {
                out: 350.into(),
                r#in: 50.into(),
            },
        )
        .emitted_is::<TransferParties>("a-1", |entries| {
            entries.iter().map(|e| e.state.clone()).eq([
                PartyTotals {
                    out: 300.into(),
                    r#in: 0.into(),
                },
                PartyTotals {
                    out: 350.into(),
                    r#in: 0.into(),
                },
                PartyTotals {
                    out: 350.into(),
                    r#in: 50.into(),
                },
            ])
        })
        .check();
}

#[test]
fn the_wrong_emitted_events_show_expected_and_actual() {
    let a1 = Account::at("a-1");
    let failure = story()
        .scenario()
        .given(&a1, [deposited(5000, 5000)])
        .emitted::<LargeMovements, _>("a-1", [large(4000)])
        .outcome()
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "Emitted: LargeMovements(a-1)\n  expected [LargeMovement { amount: 4000 }]\n  actual   [LargeMovement { amount: 5000 }]"
    );
}

struct Ping;
struct Pong;
impl View for Ping {
    const NAME: &'static str = "Ping";
    type State = ();
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Emitted<Pong>>();
    }
}
impl View for Pong {
    const NAME: &'static str = "Pong";
    type State = ();
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Emitted<Ping>>();
    }
}
impl Folds<Emitted<Pong>> for Ping {}
impl Folds<Emitted<Ping>> for Pong {}

#[test]
fn views_must_fold_views_of_the_model_and_no_cycle() {
    let problems = Model::builder("Loop")
        .aggregate::<Account>()
        .view::<Ping>()
        .view::<Pong>()
        .view::<RepeatedMovements>()
        .policy::<MovementReview>()
        .build()
        .err()
        .unwrap()
        .problems;
    assert_eq!(
        problems,
        [
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("RepeatedMovements".into()),
                missing: MissingSource::NoView("LargeMovements".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Policy("MovementReview".into()),
                missing: MissingSource::NoView("LargeMovements".into()),
            },
            DefinitionProblem::ViewCycle(vec!["Ping".into(), "Pong".into(), "Ping".into()]),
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
struct AccountActivity;
impl View for AccountActivity {
    const NAME: &'static str = "AccountActivity";
    type State = Activity;
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>().from::<Transfer>();
    }
}
impl Folds<Account> for AccountActivity {
    fn fold(mut state: Activity, fold: &Fold<'_, Account>) -> Activity {
        if let AccountEvent::MoneyDeposited { amount, .. } = fold.event {
            state.deposited += *amount;
        }
        state
    }
}
impl Folds<Transfer> for AccountActivity {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, .. } => vec![To::key(from)],
            _ => vec![],
        }
    }
    fn fold(mut state: Activity, fold: &Fold<'_, Transfer>) -> Activity {
        if let TransferEvent::TransferRequested { amount, .. } = fold.event {
            state.sent += *amount;
        }
        state
    }
}

#[test]
fn a_view_folds_every_source_its_type_lists_into_one_key_space() {
    let model = Model::builder("Activity")
        .aggregate::<Account>()
        .aggregate::<Transfer>()
        .view::<AccountActivity>()
        .build()
        .expect("a model");
    let (a1, t1) = (Account::at("a-1"), Transfer::at("t-1"));
    Story::new(model)
        .scenario()
        .given(&a1, [deposited(500, 500)])
        .view::<AccountActivity>(
            "a-1",
            Activity {
                deposited: 500.into(),
                sent: 0.into(),
            },
        )
        .given(&t1, [requested("a-1", "a-2", 200)])
        .view::<AccountActivity>(
            "a-1",
            Activity {
                deposited: 500.into(),
                sent: 200.into(),
            },
        )
        .view_none::<AccountActivity>("a-2")
        .check();
}

/// A view that lists one source twice.
struct Echoes;
impl View for Echoes {
    const NAME: &'static str = "Echoes";
    type State = ();
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>().from::<Account>();
    }
}
impl Folds<Account> for Echoes {}

#[test]
fn a_view_lists_each_source_once_and_is_registered_once() {
    let error = Model::builder("Doubled")
        .aggregate::<Account>()
        .view::<Echoes>()
        .view::<AccountSummary>()
        .view::<AccountSummary>()
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::SourceTwice {
                consumer: Consumer::View("Echoes".into()),
                origin: Origin::Aggregate("Account".into()),
            },
            DefinitionProblem::Duplicate {
                kind: BlockKind::View,
                name: "AccountSummary".into(),
            },
        ]
    );
    assert_eq!(
        error.to_string(),
        "the model Doubled is not well defined:\n  - the view Echoes folds the aggregate Account twice\n  - two views are named AccountSummary"
    );
}

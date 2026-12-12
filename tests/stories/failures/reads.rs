//! A read of what the model does not hold dies at the read: a rule's stops `Verify` with its
//! death, a policy's fails the story; a read of the model's own blocks finds them.

use alchemy_domain_test::dynamic::{StreamRef, Val};
use alchemy_domain_test::model::{ModelBuilder, World, Written};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::{After, WhiteBox};
use alchemy_domain_test::verify::ModelProperty;
use bank_domain::*;

/// Another aggregate that calls itself `Account`, holding the state `Account` holds.
#[derive(Block)]
#[block(name = "Account")]
struct Twin;

impl Aggregate for Twin {
    type State = AccountState;
    type Event = AccountEvent;
    type Commands = ();
    fn evolve(state: AccountState, _: &AccountEvent, _: &Envelope<'_>) -> AccountState {
        state
    }
}

/// Another stream that calls itself `AccountCard`.
#[derive(Debug, Stream)]
#[stream(name = "AccountCard", event = CardEvent)]
struct OtherCard;

/// Another view that calls itself `AccountSummary`, with the state it keeps.
#[derive(View)]
#[view(name = "AccountSummary", state = Summary, sources(Account))]
struct SummaryTwin;

impl Folds<Account> for SummaryTwin {
    fn fold(summary: Summary, _: &Fold<'_, Account>) -> Summary {
        summary
    }
}

/// The bank's account, its summary and its cards.
fn readers() -> ModelBuilder {
    Model::builder("Readers")
        .aggregate(Account)
        .view(AccountSummary.validated_by(|_| AccountSummary))
        .projection(|_| AccountCards)
        .stream(AccountCard.validated_by(|_| AccountCard))
}

/// A rule's read of a type the model holds under another name, or of a block it does not
/// hold, finds nothing, and the rule dies of it: `Verify` stops with its death.
#[test]
#[story]
fn a_rule_that_reads_what_the_model_does_not_hold_dies_of_it() {
    type Rule = Written<fn(&World<'_>) -> bool>;
    let rules: [(&str, Rule, &str); 4] = [
        (
            "NoTwinState",
            rule!(|world| world.state(&Twin::at("a-1")) == AccountState::Unopened),
            "the model Readers has an aggregate Account of another type",
        ),
        (
            "NoTwinSummary",
            rule!(|world| world.view(SummaryTwin, "a-1").is_none()),
            "the model Readers has a view AccountSummary of another type",
        ),
        (
            "NoOtherCard",
            rule!(|world| world.entries(OtherCard, "a-1").is_empty()),
            "the model Readers has a stream AccountCard of another type",
        ),
        (
            "NoLargeMovement",
            rule!(|world| world.emitted(LargeMovements, "a-1").is_empty()),
            "the model Readers has no view LargeMovements",
        ),
    ];
    for (name, rule, why) in rules {
        let in_memory = InMemory::new(readers().invariant(name, rule).build().unwrap());
        let not = Verify::new(&in_memory)
            .provide(CurrentActor::Customer("sam"))
            .commands([act(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })])
            .walks(0, 0)
            .run()
            .expect_err(name);
        let stopped = not.report.stopped.expect("the rule's death stops the search");
        assert_eq!(stopped.property, ModelProperty::NeverDies, "{name}");
        assert_eq!(
            stopped.detail,
            format!("the rule Readers.{name} read what the model does not hold: {why}")
        );
    }
}

/// Dies unless it finds the model's own account, summary and card.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
struct ReadsOwn;

impl Reacts<Account> for ReadsOwn {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyDeposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let id = trigger.source.id();
        let opened = cx.state(&Account::at(id)).await != AccountState::Unopened;
        let summed = cx.view(AccountSummary, id).await.is_some();
        let carded = !cx.entries(AccountCard, id).await.is_empty();
        if !(opened && summed && carded) {
            cx.defect::<()>(format!("opened: {opened}, summed: {summed}, carded: {carded}")).await;
        }
    }
}

/// The deposit to a-1 that sets a policy off, after the opening of a-1.
#[story]
fn deposited() -> Story<WhiteBox, After<DepositMoney>> {
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .then(
            &Account::at("a-1"),
            [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }],
        )
        .when(DepositMoney { account_id: "a-1", amount: 10 })
        .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 10, balance_after: 10 }])
}

#[test]
#[story]
fn a_policy_reads_the_model_s_own_blocks() {
    deposited().check_on(&InMemory::new(readers().policy(|_| ReadsOwn).build().unwrap()));
}

/// A read of a block the model does not hold: of a type of its aggregate's, view's or stream's
/// name, or of a view it has none of; or by name, of a block it holds typed or does not have.
#[derive(Clone, Copy, Debug)]
enum Foreign {
    Twin,
    SummaryTwin,
    OtherCard,
    LargeMovements,
    AccountByName,
    SummaryByName,
    CardByName,
    NoAggregateByName,
    NoViewByName,
    NoStreamByName,
}

/// Reads what the model does not hold on each deposit, and dies if it finds anything there.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
struct ReadsForeign(Foreign);

impl Reacts<Account> for ReadsForeign {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyDeposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let id = trigger.source.id();
        let found = match self.0 {
            Foreign::Twin => cx.state(&Twin::at(id)).await != AccountState::Unopened,
            Foreign::SummaryTwin => cx.view(SummaryTwin, id).await.is_some(),
            Foreign::OtherCard => !cx.entries(OtherCard, id).await.is_empty(),
            Foreign::LargeMovements => cx.view(LargeMovements, id).await.is_some(),
            Foreign::AccountByName => {
                opened(&cx.state_of(&StreamRef::aggregate("Account", id)).await)
            }
            Foreign::SummaryByName => cx.view_of(&"AccountSummary".into(), id).await.is_some(),
            Foreign::CardByName => !cx.entries_of(&"AccountCard".into(), id).await.is_empty(),
            Foreign::NoAggregateByName => {
                opened(&cx.state_of(&StreamRef::aggregate("Vault", id)).await)
            }
            Foreign::NoViewByName => cx.view_of(&"Nowhere".into(), id).await.is_some(),
            Foreign::NoStreamByName => !cx.entries_of(&"Nowhere".into(), id).await.is_empty(),
        };
        if found {
            cx.defect::<()>(format!("found what {:?} names", self.0)).await;
        }
    }
}

/// Whether an account's state, read by name, is one opened.
fn opened(state: &Val) -> bool {
    state.downcast_ref::<AccountState>().is_some_and(|state| *state != AccountState::Unopened)
}

/// Upstream gives a policy only the model's blocks, so its read of another does not type-check.
#[test]
#[story]
fn a_policy_that_reads_what_the_model_does_not_hold_dies_of_it() {
    let reads = [
        (Foreign::Twin, "the model Readers has an aggregate Account of another type"),
        (Foreign::SummaryTwin, "the model Readers has a view AccountSummary of another type"),
        (Foreign::OtherCard, "the model Readers has a stream AccountCard of another type"),
        (Foreign::LargeMovements, "the model Readers has no view LargeMovements"),
        (Foreign::AccountByName, "the model Readers has an aggregate Account of another type"),
        (Foreign::SummaryByName, "the model Readers has a view AccountSummary of another type"),
        (Foreign::CardByName, "the model Readers has a stream AccountCard of another type"),
        (Foreign::NoAggregateByName, "the model Readers has no aggregate Vault"),
        (Foreign::NoViewByName, "the model Readers has no view Nowhere"),
        (Foreign::NoStreamByName, "the model Readers has no stream Nowhere"),
    ];
    for (read, why) in reads {
        let in_memory =
            InMemory::new(readers().policy(move |_| ReadsForeign(read)).build().unwrap());
        let failed = deposited().outcome_on(&in_memory).expect_err("the policy dies");
        assert_eq!(
            failed.reason(),
            format!(
                "a policy or projection failed: policy ReadsForeign ← MoneyDeposited (Account/a-1#2) died: {why}"
            ),
            "{read:?}"
        );
    }
}

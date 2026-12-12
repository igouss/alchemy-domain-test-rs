//! What the model is not fails the step or the declaration: an aggregate it lacks, a name that
//! is two types, a source of another type, a stream with two writers.

use super::{failure, withdraw};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::dynamic::{StreamRef, Val};
use alchemy_domain_test::model::{
    BlockKind, Consumer, DefinitionProblem, MissingSource, ModelBuilder, World, Written,
};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::Input;
use alchemy_domain_test::story::{After, WhiteBox};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::verify::ModelProperty;
use bank_domain::*;

#[test]
#[story]
fn a_command_of_an_aggregate_the_model_lacks_fails_the_step() {
    let model = Model::builder("Tiny").aggregate(Transfer).build().unwrap();
    let failed = Story::new()
        .when(withdraw(1))
        .rejected(WithdrawRejection::NotOwner)
        .outcome_on(&InMemory::new(model))
        .expect_err("the story fails");
    assert_eq!(
        failed.reason(),
        "When: nothing in the model Tiny decides WithdrawMoney: list it in its aggregate's commands, or host the decision of it"
    );
}

/// A query named `$name` that answers itself 0, waiting for the `$kind` `$waited`.
macro_rules! query {
    ($ty:ident, $name:literal $(, $kind:ident = $waited:ty)?) => {
        #[derive(Query)]
        #[query(name = $name, output = i64 $(, waits($kind = $waited))?)]
        struct $ty;

        impl Answers<$ty> for $ty {
            fn answer(&self, (): &(), _: &Ask<'_>) -> Exit<i64, Never> {
                Exit::Success(0)
            }
        }
    };
}

query!(Totals, "Totals", projection = AccountCards);
query!(Unheld, "Unheld", view = LargeMovements);
query!(Deposit, "DepositMoney");
query!(Named, "AccountSummary");

/// A second writer of the `AccountCard` stream.
#[derive(Projection)]
#[projection(sources(Account), writes(AccountCard))]
struct AlsoCards;

impl Projects<Account> for AlsoCards {
    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

#[test]
fn a_declaration_lists_every_problem() {
    let refused = [
        (
            Model::builder("Broken")
                .aggregate(Transfer)
                .aggregate(Transfer)
                .view(AccountSummary.validated_by(|_| AccountSummary))
                .policy(|_| SettlementRefund),
            "the model Broken is not well defined:\n  - two aggregates are named Transfer\n  - the view AccountSummary folds Account, which is not an aggregate of the model\n  - the policy SettlementRefund reacts to Account, which is not an aggregate of the model",
        ),
        // Upstream: Query.test.ts "refuses a query that reads from a projection the model doesn't host"
        (
            Model::builder("QueryLonely")
                .aggregate(Account)
                .view(AccountSummary.validated_by(|_| AccountSummary))
                .query(Totals, |_| Totals),
            "the model QueryLonely is not well defined:\n  - Totals waits for AccountCards, which is not in the Domain",
        ),
        // Upstream: Query.test.ts "refuses a model with a query named like one of its commands"
        (
            Model::builder("QueryTwice").aggregate(Account).query(Deposit, |_| Deposit),
            "the model QueryTwice is not well defined:\n  - Two entities are named 'DepositMoney'",
        ),
        // Upstream: Query.test.ts "refuses a model with every query problem at once", but the
        // paged query with no `success`, which cannot be declared (a paged query's row type is fixed).
        (
            Model::builder("QueryBroken")
                .aggregate(Account)
                .view(AccountSummary.validated_by(|_| AccountSummary))
                .query(Named, |_| Named)
                .query(Totals, |_| Totals)
                .query(Unheld, |_| Unheld)
                .query(Totals, |_| Totals),
            "the model QueryBroken is not well defined:\n  - two queries are named Totals\n  - Two entities are named 'AccountSummary'\n  - Totals waits for AccountCards, which is not in the Domain\n  - Unheld waits for LargeMovements, which is not in the Domain",
        ),
        // Upstream: Projection.test.ts "refuses a second writer for one stream"
        (
            Model::builder("TwoWriters")
                .aggregate(Account)
                .view(AccountSummary.validated_by(|_| AccountSummary))
                .projection(|_| AccountCards)
                .projection(|_| AlsoCards)
                .stream(AccountCard.validated_by(|_| AccountCard)),
            "the model TwoWriters is not well defined:\n  - AccountCard has two writers, AccountCards and AlsoCards: a stream key has exactly one",
        ),
    ];
    for (model, problems) in refused {
        assert_eq!(model.build().expect_err(problems).to_string(), problems);
    }
}

/// Another type that calls itself `Account`.
#[derive(Block)]
#[block(name = "Account")]
struct Impostor;

impl Aggregate for Impostor {
    type State = ();
    type Event = ();
    type Commands = Impersonate;
    fn evolve((): (), (): &(), _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Impersonate;

impl Handles<Impersonate> for Impostor {
    fn target(_: &Impersonate) -> String {
        "a-1".to_string()
    }
    fn decide((): &(), _: &Impersonate, _: &Cx<'_>) -> Result<Vec<()>, Never> {
        Ok(vec![()])
    }
    fn reply((): &(), _: &Impersonate) {}
}

/// A second view that calls itself `AccountSummary`.
#[derive(View)]
#[view(name = "AccountSummary", sources(Account))]
struct OtherSummary;

impl Folds<Account> for OtherSummary {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

/// A view that calls itself as an aggregate does.
#[derive(View)]
#[view(name = "Account", sources(Account))]
struct Shadow;

impl Folds<Account> for Shadow {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

/// A view whose name holds a `/`, as the streams `name/key` do.
#[derive(View)]
#[view(name = "Account/Summary", sources(Account))]
struct Slashed;

impl Folds<Account> for Slashed {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

#[test]
#[story]
fn a_name_is_one_type_and_one_stream_namespace() {
    let error = Model::builder("Clashing")
        .aggregate(Account)
        .view(AccountSummary.validated_by(|_| AccountSummary))
        .view(OtherSummary)
        .view(Shadow)
        .view(Slashed)
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::Duplicate { kind: BlockKind::View, name: "AccountSummary" },
            DefinitionProblem::BadName { kind: BlockKind::View, name: "Account/Summary" },
            DefinitionProblem::DuplicateName { name: "Account" },
        ]
    );
}

/// A second view that calls itself `LargeMovements`.
#[derive(View)]
#[view(name = "LargeMovements", sources(Account))]
struct OtherLarge;

impl Folds<Account> for OtherLarge {}

#[test]
#[story]
fn a_view_s_source_is_the_model_s_block_of_its_type() {
    let error = Model::builder("Impostors")
        .aggregate(Impostor)
        .view(AccountSummary.validated_by(|_| AccountSummary))
        .view(OtherLarge)
        .view(RepeatedMovements)
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("AccountSummary"),
                missing: MissingSource::OtherAggregate("Account"),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("LargeMovements"),
                missing: MissingSource::OtherAggregate("Account"),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("RepeatedMovements"),
                missing: MissingSource::OtherView("LargeMovements"),
            },
        ]
    );
}

#[test]
#[story]
fn a_command_of_another_type_of_the_model_s_aggregate_name_fails_the_step() {
    let failed = failure(&Story::new().when(Impersonate).then_nothing(&Impostor::at("a-1")));
    assert_eq!(
        failed.reason(),
        "When: nothing in the model Bank decides Impersonate: list it in its aggregate's commands, or host the decision of it"
    );
    let failed = failure(&Story::new().given(&Impostor::at("a-1"), [()]));
    assert_eq!(failed.reason(), "Given: the model Bank has an aggregate Account of another type");
}

#[test]
fn a_consumer_s_source_and_a_saga_s_name_are_the_model_s_one_type() {
    let error = Model::builder("Impostors")
        .aggregate(Impostor)
        .view(OtherSummary)
        .policy(|_| SettlementRefund)
        .projection(|_| AccountCards)
        .stream(AccountCard.validated_by(|_| AccountCard))
        .rewrite::<ForgetOwner>()
        .compaction(BringForward, |_| BringForward)
        .saga(EraseCustomer, |_| EraseCustomer)
        .saga(EraseCustomer, |_| EraseCustomer)
        .build()
        .expect_err("not well defined");
    assert_snapshot!(
        "a_consumer_s_source_and_a_saga_s_name_are_the_model_s_one_type",
        error.to_string()
    );
}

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

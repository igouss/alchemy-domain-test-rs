//! What the model is not fails the step or the declaration: an aggregate it lacks, a name that
//! is two types, a source of another type, a stream with two writers.

use super::{failure, withdraw};
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};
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

/// A query named `$name` that answers itself 0, waiting for what `$listed` lists.
macro_rules! query {
    ($ty:ident, $name:literal $(, |$waits:ident| $listed:expr)?) => {
        struct $ty;

        impl Query for $ty {
            const NAME: &'static str = $name;
            type Input = ();
            type Output = i64;
            type Rejection = Never;
            $(fn waits_for($waits: &mut Waits) {
                $listed;
            })?
            type Context = ();
        }

        impl Answers<$ty> for $ty {
            fn answer(&self, (): &(), _: &Ask<'_>) -> Exit<i64, Never> {
                Exit::Success(0)
            }
        }
    };
}

query!(Totals, "Totals", |waits| waits.projection::<AccountCards>());
query!(Unheld, "Unheld", |waits| waits.view::<LargeMovements>());
query!(Deposit, "DepositMoney");
query!(Named, "AccountSummary");

/// A second writer of the `AccountCard` stream.
struct AlsoCards;

impl Projection for AlsoCards {
    const NAME: &'static str = "AlsoCards";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().writes::<AccountCard>();
    }
}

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
                .guarded_view(AccountSummary, |_| AccountSummary)
                .policy(|_| SettlementRefund),
            "the model Broken is not well defined:\n  - two aggregates are named Transfer\n  - the view AccountSummary folds Account, which is not an aggregate of the model\n  - the policy SettlementRefund reacts to Account, which is not an aggregate of the model",
        ),
        // Upstream: Query.test.ts "refuses a query that reads from a projection the model doesn't host"
        (
            Model::builder("QueryLonely")
                .aggregate(Account)
                .guarded_view(AccountSummary, |_| AccountSummary)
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
                .guarded_view(AccountSummary, |_| AccountSummary)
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
                .guarded_view(AccountSummary, |_| AccountSummary)
                .projection(|_| AccountCards)
                .projection(|_| AlsoCards)
                .guarded_stream(AccountCard, |_| AccountCard),
            "the model TwoWriters is not well defined:\n  - AccountCard has two writers, AccountCards and AlsoCards: a stream key has exactly one",
        ),
    ];
    for (model, problems) in refused {
        assert_eq!(model.build().expect_err(problems).to_string(), problems);
    }
}

/// Another type that calls itself `Account`.
struct Impostor;

impl Aggregate for Impostor {
    const NAME: &'static str = "Account";
    type State = ();
    type Event = ();
    type Commands = Impersonate;
    fn evolve((): (), (): &(), _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Impersonate;

impl Command for Impersonate {
    const NAME: &'static str = "Impersonate";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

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
struct OtherSummary;

impl View for OtherSummary {
    const NAME: &'static str = "AccountSummary";
    type State = ();
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for OtherSummary {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

/// A view that calls itself as an aggregate does.
struct Shadow;

impl View for Shadow {
    const NAME: &'static str = "Account";
    type State = ();
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Shadow {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

/// A view whose name holds a `/`, as the streams `name/key` do.
struct Slashed;

impl View for Slashed {
    const NAME: &'static str = "Account/Summary";
    type State = ();
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Slashed {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

#[test]
#[story]
fn a_name_is_one_type_and_one_stream_namespace() {
    let error = Model::builder("Clashing")
        .aggregate(Account)
        .guarded_view(AccountSummary, |_| AccountSummary)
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
struct OtherLarge;

impl View for OtherLarge {
    const NAME: &'static str = "LargeMovements";
    type State = ();
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for OtherLarge {}

#[test]
#[story]
fn a_view_s_source_is_the_model_s_block_of_its_type() {
    let error = Model::builder("Impostors")
        .aggregate(Impostor)
        .guarded_view(AccountSummary, |_| AccountSummary)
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

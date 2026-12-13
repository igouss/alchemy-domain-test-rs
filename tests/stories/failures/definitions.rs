//! What the model is not fails the step or the declaration: an aggregate it lacks, a name that
//! is two types, a source of another type, a stream with two writers.

use super::{failure, withdraw};
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::model::{BlockKind, BlockRef, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Exit, Fold, Folds, Handles, InMemory, Message,
    Model, Story, View, story,
};
use bank_domain::*;
use std::convert::Infallible;

#[test]
#[story]
fn a_command_of_an_aggregate_the_model_lacks_fails_the_step() {
    let model = Model::builder("Tiny").aggregate(Transfer).build().unwrap();
    let failed = Story::new()
        .provide(CurrentActor::Customer("sam"))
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
            fn answer(&self, (): &(), _: &Ask<'_>) -> Exit<i64, Infallible> {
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
    fn project(&self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

/// Follows the rewrites of a source its `Sources` does not list.
#[derive(Projection)]
#[projection(sources(Account), rewrites(Transfer))]
struct Unconsumed;

impl Projects<Account> for Unconsumed {
    fn project(&self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

impl Projects<Transfer> for Unconsumed {
    fn project(&self, _: &Fold<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

impl Rewrites<Transfer> for Unconsumed {
    fn rewrite(&self, _: &Rewritten<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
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
                .view(AccountSummary)
                .policy(|_| SettlementRefund),
            "the model Broken is not well defined:\n  - two aggregates are named Transfer\n  - the view AccountSummary folds Account, which is not an aggregate of the model\n  - the policy SettlementRefund reacts to Account, which is not an aggregate of the model",
        ),
        // Upstream: Query.test.ts "refuses a query that reads from a projection the model doesn't host"
        (
            Model::builder("QueryLonely")
                .aggregate(Account)
                .view(AccountSummary)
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
                .view(AccountSummary)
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
                .view(AccountSummary)
                .projection(|_| AccountCards)
                .projection(|_| AlsoCards)
                .stream(AccountCard),
            "the model TwoWriters is not well defined:\n  - AccountCard has two writers, AccountCards and AlsoCards: a stream key has exactly one",
        ),
        (
            Model::builder("Following")
                .aggregate(Account)
                .aggregate(Transfer)
                .projection(|_| Unconsumed),
            "the model Following is not well defined:\n  - the projection Unconsumed follows the rewrites of the aggregate Transfer, which it does not consume: list it in its sources too",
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
    fn decide((): &(), _: &Impersonate, _: &Cx<'_>) -> Result<Vec<()>, Infallible> {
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
        .view(AccountSummary)
        .view(OtherSummary)
        .view(Shadow)
        .view(Slashed)
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::Duplicate(BlockRef {
                kind: BlockKind::View,
                name: "AccountSummary"
            }),
            DefinitionProblem::BadName(BlockRef { kind: BlockKind::View, name: "Account/Summary" }),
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
        .view(AccountSummary)
        .view(OtherLarge)
        .view(RepeatedMovements)
        .build()
        .expect_err("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "AccountSummary" },
                missing: MissingSource::OtherAggregate("Account"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "LargeMovements" },
                missing: MissingSource::OtherAggregate("Account"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "RepeatedMovements" },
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
        .stream(AccountCard)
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

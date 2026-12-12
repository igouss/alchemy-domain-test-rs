//! How projections and streams fail: a projection that fails or writes a stream it does not
//! list fails the story, and a model whose projections and streams are not well defined is
//! refused.

use super::opened_by;
use alchemy_domain_test::dynamic::Origin;
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::Input;
use alchemy_domain_test::stream::StreamWrites;
use bank_domain::*;

#[derive(Projection)]
#[projection(sources(Account))]
struct Broken;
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
            .view(AccountSummary.validated_by(|_| AccountSummary))
            .projection(|_| Broken)
            .projection(|_| AccountCards)
            .stream(AccountCard.validated_by(|_| AccountCard))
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

#[derive(Projection)]
#[projection(sources(Account, Account, Transfer), writes(AccountCard))]
struct AlsoCards;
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

#[derive(Projection)]
struct Nowhere;

#[test]
#[story]
fn refuses_a_model_whose_projections_and_streams_are_not_well_defined() {
    let error = Model::builder("Broken")
        .aggregate(Account)
        .view(AccountSummary.validated_by(|_| AccountSummary))
        .projection(|_| AccountCards)
        .projection(|_| AlsoCards)
        .projection(|_| Nowhere)
        .stream(AccountCard.validated_by(|_| AccountCard))
        .stream(AccountCard.validated_by(|_| AccountCard))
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
        .view(AccountSummary.validated_by(|_| AccountSummary))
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
#[derive(Stream)]
#[stream(name = "AccountCard", event = CardEvent)]
struct ForgedCard;

/// Writes `ForgedCard`.
#[derive(Projection)]
#[projection(sources(Account), writes(ForgedCard))]
struct Forger;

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
        .stream(AccountCard.validated_by(|_| AccountCard))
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

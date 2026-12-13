//! How each definition problem reads.

use super::{
    BlockKind, BlockRef, Consumer, DefinitionProblem, MissingSource, NotInModel, OnAggregate,
};
use crate::DefinitionError;
use crate::block::Origin;
use crate::model::Decider;
use alchemy_domain_derive::story;

fn shown(problems: &[DefinitionProblem]) -> Vec<String> {
    problems.iter().map(ToString::to_string).collect()
}

#[test]
#[story]
fn name_and_duplicate_problems_name_the_clash() {
    assert_eq!(
        shown(&[
            DefinitionProblem::Unnamed,
            DefinitionProblem::BadName(BlockRef { kind: BlockKind::View, name: "Account/Summary" }),
            DefinitionProblem::Duplicate(BlockRef { kind: BlockKind::Policy, name: "Review" }),
            DefinitionProblem::Duplicate(BlockRef { kind: BlockKind::ModelRule, name: "Settles" }),
            DefinitionProblem::DuplicateOperation { system: "FraudCheck", name: "score" },
            DefinitionProblem::TwoInvariants { aggregate: "Account", rule: "NeverOverdrawn" },
            DefinitionProblem::TwoRules { aggregate: "Account", rule: "NeverOverdrawn" },
            DefinitionProblem::ImplementedTwice {
                command: "Deposit",
                first: BlockRef { kind: Decider::Aggregate, name: "Account" },
                second: BlockRef { kind: Decider::Decision, name: "Deposit" },
            },
            DefinitionProblem::ImplementedTwice {
                command: "Deposit",
                first: BlockRef { kind: Decider::Aggregate, name: "Account" },
                second: BlockRef { kind: Decider::Aggregate, name: "Ledger" },
            },
            DefinitionProblem::ImplementedTwice {
                command: "Deposit",
                first: BlockRef { kind: Decider::Decision, name: "Deposit" },
                second: BlockRef { kind: Decider::Decision, name: "Deposit" },
            },
            DefinitionProblem::ListedTwice { aggregate: "Account", command: "Deposit" },
            DefinitionProblem::DuplicateName { name: "Account" },
        ]),
        [
            "the model has no name",
            "the view name \"Account/Summary\" is empty or holds a '/'",
            "two policies are named Review",
            "two of the model's rules are named Settles",
            "two operations are named FraudCheck.score",
            "Account has two invariants named NeverOverdrawn",
            "Account has two rules named NeverOverdrawn",
            "Deposit is implemented by Account and by the decision Deposit",
            "Deposit is implemented by Account and by Ledger",
            "Deposit is implemented by the decision Deposit and by another decision",
            "Account lists Deposit twice",
            "Two entities are named 'Account'",
        ]
    );
}

#[test]
#[story]
fn source_problems_name_the_consumer_and_its_source() {
    assert_eq!(
        shown(&[
            DefinitionProblem::SourceTwice {
                consumer: BlockRef { kind: Consumer::Projection, name: "AlsoCards" },
                origin: Origin::Aggregate("Account"),
            },
            DefinitionProblem::NoSources {
                consumer: BlockRef { kind: Consumer::Policy, name: "Deaf" }
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::Policy, name: "Twice" },
                missing: MissingSource::NoAggregate("Payment"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "Summary" },
                missing: MissingSource::OtherAggregate("Account"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::View, name: "RepeatedMovements" },
                missing: MissingSource::NoView("LargeMovements"),
            },
            DefinitionProblem::MissingSource {
                consumer: BlockRef { kind: Consumer::Projection, name: "Cards" },
                missing: MissingSource::OtherView("Holders"),
            },
            DefinitionProblem::FollowsUnconsumed {
                projection: "Cards",
                origin: Origin::Aggregate("Transfer"),
            },
            DefinitionProblem::ViewCycle(vec!["Ping", "Pong", "Ping"]),
        ]),
        [
            "the projection AlsoCards consumes the aggregate Account twice",
            "the policy Deaf reacts to nothing: list its sources",
            "the policy Twice reacts to Payment, which is not an aggregate of the model",
            "the view Summary folds Account, another type than the model's aggregate of that name",
            "the view RepeatedMovements folds the events of LargeMovements, which is not a view of the model",
            "the projection Cards consumes the events of Holders, another type than the model's view of that name",
            "the projection Cards follows the rewrites of the aggregate Transfer, which it does not consume: list it in its sources too",
            "the views Ping → Pong → Ping fold each other's events in a cycle",
        ]
    );
}

#[test]
#[story]
fn stream_problems_name_the_projection_and_the_stream() {
    assert_eq!(
        shown(&[
            DefinitionProblem::EmptyBatch { projection: "Ledger" },
            DefinitionProblem::ForeignStream { projection: "Forger", stream: "AccountCard" },
            DefinitionProblem::UnknownStream { projection: "AccountCards", stream: "AccountCard" },
            DefinitionProblem::TwoWriters {
                stream: "AccountCard",
                first: "AccountCards",
                second: "AlsoCards",
            },
        ]),
        [
            "the projection Ledger is registered in batches of 0: a batch holds at least one input",
            "the projection Forger writes a stream named AccountCard that is not the model's stream of that name",
            "the projection AccountCards writes AccountCard, which is not a stream of the model",
            "AccountCard has two writers, AccountCards and AlsoCards: a stream key has exactly one",
        ]
    );
}

#[test]
#[story]
fn what_is_not_in_the_model_names_what_the_model_lacks() {
    let absent = NotInModel::Absent {
        model: "Registrations",
        block: BlockRef { kind: BlockKind::Aggregate, name: "UsernameClaim" },
    };
    let other = NotInModel::OtherType {
        model: "Bank",
        block: BlockRef { kind: BlockKind::Aggregate, name: "Account" },
    };
    assert_eq!(
        shown(&[
            DefinitionProblem::Unhosted {
                by: BlockRef { kind: OnAggregate::Decision, name: "RegisterCustomer" },
                why: absent.clone(),
            },
            DefinitionProblem::Unhosted {
                by: BlockRef { kind: OnAggregate::Rewrite, name: "Redact" },
                why: other.clone()
            },
            DefinitionProblem::Unhosted {
                by: BlockRef { kind: OnAggregate::Compaction, name: "Roll" },
                why: absent.clone(),
            },
            DefinitionProblem::Unhosted {
                by: BlockRef { kind: OnAggregate::Relation, name: "AClaimHasACustomer" },
                why: absent,
            },
        ]),
        [
            "the decision RegisterCustomer reads: the model Registrations has no aggregate UsernameClaim",
            "the rewrite Redact rewrites: the model Bank has an aggregate Account of another type",
            "the compaction Roll compacts: the model Registrations has no aggregate UsernameClaim",
            "the relation AClaimHasACustomer relates: the model Registrations has no aggregate UsernameClaim",
        ]
    );
    let view = NotInModel::OtherType {
        model: "Bank",
        block: BlockRef { kind: BlockKind::View, name: "Summary" },
    };
    let undecided = NotInModel::Undecided { model: "Accounts", command: "TransferMoney" };
    assert_eq!(
        [view.to_string(), undecided.to_string()],
        [
            "the model Bank has a view Summary of another type",
            "nothing in the model Accounts decides TransferMoney: list it in its aggregate's commands, or host the decision of it",
        ]
    );
}

#[test]
#[story]
fn a_definition_error_lists_its_problems() {
    let error = DefinitionError {
        model: "Broken",
        problems: vec![
            DefinitionProblem::Unnamed,
            DefinitionProblem::NoSources {
                consumer: BlockRef { kind: Consumer::Projection, name: "Nowhere" },
            },
        ],
    };
    assert_eq!(
        error.to_string(),
        "the model Broken is not well defined:\n  - the model has no name\n  - the projection Nowhere consumes nothing: list its sources"
    );
}

//! How each definition problem reads.

use super::{
    BlockKind, Consumer, DefinitionError, DefinitionProblem, MissingSource, NotInModel, OnAggregate,
};
use crate::dynamic::Origin;
use crate::model::Decider;

fn shown(problems: &[DefinitionProblem]) -> Vec<String> {
    problems.iter().map(ToString::to_string).collect()
}

#[test]
fn name_and_duplicate_problems_name_the_clash() {
    assert_eq!(
        shown(&[
            DefinitionProblem::Unnamed,
            DefinitionProblem::BadName {
                kind: BlockKind::View,
                name: "Account/Summary".into(),
            },
            DefinitionProblem::Duplicate {
                kind: BlockKind::Policy,
                name: "Review".into(),
            },
            DefinitionProblem::Duplicate {
                kind: BlockKind::ModelRule,
                name: "Settles".into(),
            },
            DefinitionProblem::DuplicateOperation {
                system: "FraudCheck".into(),
                name: "score".into(),
            },
            DefinitionProblem::TwoInvariants {
                aggregate: "Account".into(),
                rule: "NeverOverdrawn".into(),
            },
            DefinitionProblem::TwoRules {
                aggregate: "Account".into(),
                rule: "NeverOverdrawn".into(),
            },
            DefinitionProblem::TwoDeciders {
                command: "Deposit".into(),
                first: Decider::Aggregate("Account".into()),
                second: Decider::Decision("DepositTwice".into()),
            },
            DefinitionProblem::DuplicateName {
                name: "Account".into(),
            },
        ]),
        [
            "the model has no name",
            "the view name \"Account/Summary\" is empty or holds a '/'",
            "two policies are named Review",
            "two of the model's rules are named Settles",
            "two operations are named FraudCheck.score",
            "Account has two invariants named NeverOverdrawn",
            "Account has two rules named NeverOverdrawn",
            "Deposit is decided by the aggregate Account and by the decision DepositTwice: a command has one decider",
            "Two entities are named 'Account'",
        ]
    );
}

#[test]
fn source_problems_name_the_consumer_and_its_source() {
    assert_eq!(
        shown(&[
            DefinitionProblem::SourceTwice {
                consumer: Consumer::Projection("AlsoCards".into()),
                origin: Origin::Aggregate("Account".into()),
            },
            DefinitionProblem::NoSources {
                consumer: Consumer::Policy("Deaf".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Policy("Twice".into()),
                missing: MissingSource::NoAggregate("Payment".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("Summary".into()),
                missing: MissingSource::OtherAggregate("Account".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("RepeatedMovements".into()),
                missing: MissingSource::NoView("LargeMovements".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::Projection("Cards".into()),
                missing: MissingSource::OtherView("Holders".into()),
            },
            DefinitionProblem::FollowsUnconsumed {
                projection: "Cards".into(),
                origin: Origin::Aggregate("Transfer".into()),
            },
            DefinitionProblem::ViewCycle(vec!["Ping".into(), "Pong".into(), "Ping".into()]),
        ]),
        [
            "the projection AlsoCards consumes the aggregate Account twice",
            "the policy Deaf reacts to nothing: list its sources",
            "the policy Twice reacts to Payment, which is not an aggregate of the model",
            "the view Summary folds Account, another type than the model's aggregate of that name",
            "the view RepeatedMovements folds the events of LargeMovements, which is not a view of the model",
            "the projection Cards consumes the events of Holders, another type than the model's view of that name",
            "the projection Cards follows the rewrites of the aggregate Transfer, which it does not consume: list it with from first",
            "the views Ping → Pong → Ping fold each other's events in a cycle",
        ]
    );
}

#[test]
fn stream_problems_name_the_projection_and_the_stream() {
    assert_eq!(
        shown(&[
            DefinitionProblem::ForeignStream {
                projection: "Forger".into(),
                stream: "AccountCard".into(),
            },
            DefinitionProblem::UnknownStream {
                projection: "AccountCards".into(),
                stream: "AccountCard".into(),
            },
            DefinitionProblem::TwoWriters {
                stream: "AccountCard".into(),
                first: "AccountCards".into(),
                second: "AlsoCards".into(),
            },
        ]),
        [
            "the projection Forger writes a stream named AccountCard that is not the model's stream of that name",
            "the projection AccountCards writes AccountCard, which is not a stream of the model",
            "AccountCard has two writers, AccountCards and AlsoCards: a stream key has exactly one",
        ]
    );
}

#[test]
fn what_is_not_in_the_model_names_what_the_model_lacks() {
    let absent = NotInModel::Absent {
        model: "Registrations".into(),
        kind: BlockKind::Aggregate,
        name: "UsernameClaim".into(),
    };
    let other = NotInModel::OtherType {
        model: "Bank".into(),
        kind: BlockKind::Aggregate,
        name: "Account".into(),
    };
    assert_eq!(
        shown(&[
            DefinitionProblem::Unhosted {
                by: OnAggregate::Decision("RegisterCustomer".into()),
                why: absent.clone(),
            },
            DefinitionProblem::Unhosted {
                by: OnAggregate::Rewrite("Redact".into()),
                why: other.clone(),
            },
            DefinitionProblem::Unhosted {
                by: OnAggregate::Compaction("Roll".into()),
                why: absent.clone(),
            },
            DefinitionProblem::Unhosted {
                by: OnAggregate::Relation("AClaimHasACustomer".into()),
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
        model: "Bank".into(),
        kind: BlockKind::View,
        name: "Summary".into(),
    };
    let undecided = NotInModel::Undecided {
        model: "Accounts".into(),
        command: "TransferMoney".into(),
    };
    assert_eq!(
        [view.to_string(), undecided.to_string()],
        [
            "the model Bank has a view Summary of another type",
            "nothing in the model Accounts decides TransferMoney: list it in its aggregate's commands, or host the decision of it",
        ]
    );
}

#[test]
fn a_definition_error_lists_its_problems() {
    let error = DefinitionError {
        model: "Broken".into(),
        problems: vec![
            DefinitionProblem::Unnamed,
            DefinitionProblem::NoSources {
                consumer: Consumer::Projection("Nowhere".into()),
            },
        ],
    };
    assert_eq!(
        error.to_string(),
        "the model Broken is not well defined:\n  - the model has no name\n  - the projection Nowhere consumes nothing: list its sources"
    );
}

//! What the model is not fails the step, or the declaration: an aggregate it
//! lacks, a name that is two types, a source of another type.

use super::{failure, story, withdraw};
use alchemy_domain_test::model::{BlockKind, Consumer, DefinitionProblem, MissingSource};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
fn a_command_of_an_aggregate_the_model_lacks_fails_the_step() {
    let model = Model::builder("Tiny")
        .aggregate::<Transfer>()
        .build()
        .unwrap();
    let failed = failure(
        Story::new(model)
            .scenario()
            .when(withdraw(1))
            .rejected(WithdrawRejection::NotOwner),
    );
    assert_eq!(
        failed.reason(),
        "When: nothing in the model Tiny decides WithdrawMoney: list it in its aggregate's commands, or host the decision of it"
    );
}

#[test]
fn a_declaration_lists_every_problem() {
    let error = Model::builder("Broken")
        .aggregate::<Transfer>()
        .aggregate::<Transfer>()
        .view::<AccountSummary>()
        .policy::<FraudScreening>()
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.to_string(),
        "the model Broken is not well defined:\n  - two aggregates are named Transfer\n  - the view AccountSummary folds Account, which is not an aggregate of the model\n  - the policy FraudScreening reacts to Account, which is not an aggregate of the model"
    );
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
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Slashed {
    fn fold((): (), _: &Fold<'_, Account>) {}
}

#[test]
fn a_name_is_one_type_and_one_stream_namespace() {
    let error = Model::builder("Clashing")
        .aggregate::<Account>()
        .view::<AccountSummary>()
        .view::<OtherSummary>()
        .view::<Shadow>()
        .view::<Slashed>()
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::Duplicate {
                kind: BlockKind::View,
                name: "AccountSummary".into(),
            },
            DefinitionProblem::BadName {
                kind: BlockKind::View,
                name: "Account/Summary".into(),
            },
            DefinitionProblem::DuplicateName {
                name: "Account".into(),
            },
        ]
    );
}

/// A second view that calls itself `LargeMovements`.
struct OtherLarge;

impl View for OtherLarge {
    const NAME: &'static str = "LargeMovements";
    type State = ();
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for OtherLarge {}

#[test]
fn a_view_s_source_is_the_model_s_block_of_its_type() {
    let error = Model::builder("Impostors")
        .aggregate::<Impostor>()
        .view::<AccountSummary>()
        .view::<OtherLarge>()
        .view::<RepeatedMovements>()
        .build()
        .err()
        .expect("not well defined");
    assert_eq!(
        error.problems,
        [
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("AccountSummary".into()),
                missing: MissingSource::OtherAggregate("Account".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("LargeMovements".into()),
                missing: MissingSource::OtherAggregate("Account".into()),
            },
            DefinitionProblem::MissingSource {
                consumer: Consumer::View("RepeatedMovements".into()),
                missing: MissingSource::OtherView("LargeMovements".into()),
            },
        ]
    );
}

#[test]
fn a_command_of_another_type_of_the_model_s_aggregate_name_fails_the_step() {
    let failed = failure(
        story()
            .scenario()
            .when(Impersonate)
            .then_nothing(&Impostor::at("a-1")),
    );
    assert_eq!(
        failed.reason(),
        "When: nothing in the model Bank decides Impersonate: list it in its aggregate's commands, or host the decision of it"
    );
    let failed = failure(story().scenario().given(&Impostor::at("a-1"), [()]));
    assert_eq!(
        failed.reason(),
        "Given: the model Bank has an aggregate Account of another type"
    );
}

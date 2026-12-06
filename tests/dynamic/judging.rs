//! What a command declares it decides, the events it records and the
//! rejections it refuses with (upstream's `events` and `rejects`): a
//! decider that answers anything else fails what sent the command with
//! upstream's `UndeclaredDecision`, before the aggregate's own declaration
//! is checked, and nothing it decided commits. A decision that answers an
//! event it did not record on an instance it read fails it with upstream's
//! `UnreadRecord`, in its place among what it recorded.

use super::{counter, msg, recording, touched};
use alchemy_domain_test::dynamic::{
    AggregateSpec, DecisionSpec, DynEffects, DynScenario, Halt, ModelSpec, Name, Origin,
    PolicyHandler, PolicySourceSpec, PolicySpec, ReadsVal, Val,
};
use alchemy_domain_test::host::{DynHost, Host, SendOptions};
use alchemy_domain_test::story::{Story, StoryFailure};
use std::rc::Rc;

/// `Counter`, declaring `Added` and `Loud`: `Add` declares `Added` and
/// `NotPositive`; `Shout` records `Loud` and declares only `Added`;
/// `Grumble` refuses with `NotPositive` and declares only `TooLarge`.
fn declaring() -> AggregateSpec {
    AggregateSpec::new(
        "Counter",
        msg("Count", "", 0),
        |_: &mut Val, _: &Val, _: &_| Ok(()),
    )
    .events(["Added", "Loud"])
    .command(
        recording("Add", "Added")
            .events(["Added"])
            .rejects(["NotPositive"]),
    )
    .command(recording("Shout", "Loud").events(["Added"]))
    .command(recording("Grumble", "Added").rejects(["TooLarge"]))
}

/// A model of `declaring` and `more`.
fn model(more: impl FnOnce(ModelSpec) -> ModelSpec) -> alchemy_domain_test::model::Model {
    more(ModelSpec::new("Judged").aggregate(declaring()))
        .build()
        .expect("the model is well defined")
}

/// A story of `model(more)` that fails.
fn failure_of(more: impl FnOnce(ModelSpec) -> ModelSpec, scenario: DynScenario) -> StoryFailure {
    match scenario.outcome(&Story::new(model(more))) {
        Err(Halt::Failed(failure)) => failure,
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

#[test]
fn what_a_command_declares_is_decided() {
    DynScenario::new()
        .when(msg("Add", "c-1", 2))
        .then(&counter(), [msg("Added", "c-1", 2)])
        .when(msg("Add", "c-1", 0))
        .rejected(msg("NotPositive", "c-1", 0))
        .outcome(&Story::new(model(|model| model)))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

#[test]
fn an_event_the_command_does_not_declare_fails_its_step_and_commits_nothing() {
    // `Counter` declares `Loud`; `Shout` does not.
    let failed = failure_of(
        |model| model,
        DynScenario::new().when(msg("Shout", "c-1", 1)),
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Counter.decide.Shout returned 'Loud', which Shout does not declare in events"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec![])]);
}

#[test]
fn a_rejection_the_command_does_not_declare_fails_its_step() {
    let failed = failure_of(
        |model| model,
        DynScenario::new().when(msg("Grumble", "c-1", 0)),
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Counter.decide.Grumble returned 'NotPositive', which Grumble does not declare in rejects"
    );
}

#[test]
fn the_command_is_judged_before_its_aggregate() {
    // Neither `Shout` nor `Counter` declares `Whisper`: the command's
    // declaration is judged first, as upstream's Kernel judges before it commits.
    let failed = failure_of(
        |model| {
            model.aggregate(
                AggregateSpec::new(
                    "Quiet",
                    msg("Count", "", 0),
                    |_: &mut Val, _: &Val, _: &_| Ok(()),
                )
                .events(["Hushed"])
                .command(recording("Whisper", "Whispered").events(["Hushed"])),
            )
        },
        DynScenario::new().when(msg("Whisper", "q-1", 1)),
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Quiet.decide.Whisper returned 'Whispered', which Whisper does not declare in events"
    );
}

#[test]
fn a_policy_whose_command_answers_an_undeclared_event_dies() {
    let shouting: PolicyHandler = Rc::new(|_, cx: alchemy_domain_test::effects::Effects, _| {
        Box::pin(async move {
            drop(cx.send_val(msg("Shout", "c-1", 1)).await);
        })
    });
    let failed = failure_of(
        |model| {
            model.policy(
                PolicySpec::new("Shouting", move |_| Ok(shouting.clone())).source(
                    PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                        .reacts(|event: &Val| Ok(event.tag() == "Added")),
                ),
            )
        },
        DynScenario::new()
            .when(msg("Add", "c-1", 1))
            .then(&counter(), [msg("Added", "c-1", 1)]),
    );
    assert_eq!(
        failed.reason(),
        "a policy or projection failed: policy Shouting ← Added (Counter/c-1#1) died: DefinitionError: Counter.decide.Shout returned 'Loud', which Shout does not declare in events"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec!["Added"])]);
}

#[test]
fn a_host_answers_an_undeclared_decision_as_a_defect() {
    let host = Host::builder(model(|model| model)).build().unwrap();
    let refused = host
        .send_val(msg("Shout", "c-1", 1), SendOptions::id("shout-1"))
        .expect_err("an undeclared event is a defect");
    assert_eq!(
        refused.to_string(),
        "DefinitionError: Counter.decide.Shout returned 'Loud', which Shout does not declare in events"
    );
    assert_eq!(host.version_on(&counter()).unwrap(), 0);
}

/// `Move`, reading `Counter/c-1`, declaring `Added` and `NotPositive`:
/// `decide` answers what `answer` does, or refuses with `TooLarge` for a
/// command numbered over 10.
fn moving(answer: impl Fn(&ReadsVal) + 'static) -> DecisionSpec {
    DecisionSpec::new(
        "Move",
        "Move",
        |_: &Val| Ok(vec![(Name::from("Counter"), "c-1".to_string())]),
        move |recording, command: &Val, _: &_| {
            if super::of(command).n > 10 {
                return Ok(Err(msg("TooLarge", "", 10)));
            }
            answer(recording);
            Ok(Ok(()))
        },
        |_: &[_], _: &[Val], _: &Val| Ok(msg("Done", "", 0)),
    )
    .reads_aggregate("Counter")
    .events(["Added"])
    .rejects(["NotPositive"])
}

/// A story that sends `Move` to `moving(answer)`, which fails.
fn move_failure(answer: impl Fn(&ReadsVal) + 'static, n: i64) -> StoryFailure {
    failure_of(
        |model| model.decision(moving(answer)),
        DynScenario::new().when(msg("Move", "", n)),
    )
}

#[test]
fn a_decision_that_records_an_event_its_command_does_not_declare_commits_nothing() {
    let failed = move_failure(
        |recording| {
            recording.record(0, msg("Added", "c-1", 1)).unwrap();
            recording.record(0, msg("Loud", "c-1", 2)).unwrap();
        },
        1,
    );
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Move.decide.Move returned 'Loud', which Move does not declare in events"
    );
    assert_eq!(touched(&failed), [("Counter/c-1", vec![])]);
}

#[test]
fn a_decision_that_refuses_with_a_rejection_its_command_does_not_declare_fails() {
    let failed = move_failure(|_| {}, 11);
    assert_eq!(
        failed.reason(),
        "When: DefinitionError: Move.decide.Move returned 'TooLarge', which Move does not declare in rejects"
    );
}

#[test]
fn what_a_decision_answers_is_judged_in_the_order_it_answers_it() {
    let unread = "When: DefinitionError: Move returned Added, which is not an event recorded with a read instance's `record`";
    let undeclared = "When: DefinitionError: Move.decide.Move returned 'Loud', which Move does not declare in events";
    // An event it did not record on an instance it read, then one it does not declare.
    let stray_first = move_failure(
        |recording| {
            recording.stray("Added");
            recording.record(0, msg("Loud", "c-1", 2)).unwrap();
        },
        1,
    );
    assert_eq!(stray_first.reason(), unread);
    // The other way round.
    let undeclared_first = move_failure(
        |recording| {
            recording.record(0, msg("Loud", "c-1", 2)).unwrap();
            recording.stray("Added");
        },
        1,
    );
    assert_eq!(undeclared_first.reason(), undeclared);
    assert_eq!(touched(&undeclared_first), [("Counter/c-1", vec![])]);
}

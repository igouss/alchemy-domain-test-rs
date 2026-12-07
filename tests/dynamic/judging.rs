//! What a command declares it decides, the events it records and the
//! rejections it refuses with (upstream's `events` and `rejects`): a
//! decider that answers anything else fails what sent the command with
//! upstream's `UndeclaredDecision`, before the aggregate's own declaration
//! is checked, and nothing it decided commits. A decision that answers an
//! event it did not record on an instance it read fails it with upstream's
//! `UnreadRecord`, in its place among what it recorded.

use super::{counter, msg, recording, touched};
use alchemy_domain_test::dynamic::{
    AggregateSpec, DecisionSpec, DynScenario, Halt, ModelSpec, Name, Origin, PolicyHandler,
    PolicySourceSpec, PolicySpec, ReadsVal, StreamRef, Val,
};
use alchemy_domain_test::effects::Effects;
use alchemy_domain_test::host::{Host, SendOptions};
use alchemy_domain_test::story::Story;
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

/// `Move`, of `moving(answer)`, in the model.
fn move_answering(answer: impl Fn(&ReadsVal) + 'static) -> Box<dyn FnOnce(ModelSpec) -> ModelSpec> {
    Box::new(|model| model.decision(moving(answer)))
}

/// A policy `Shouting` that sends `Shout` after each `Added`.
fn shouting(model: ModelSpec) -> ModelSpec {
    let shouting: PolicyHandler = Rc::new(|_, cx: Effects, _| {
        Box::pin(async move {
            drop(cx.send_val(msg("Shout", "c-1", 1)).await);
        })
    });
    model.policy(
        PolicySpec::new("Shouting", move |_| Ok(shouting.clone())).source(
            PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                .reacts(|event: &Val| Ok(event.tag() == "Added")),
        ),
    )
}

/// An aggregate `Quiet` declaring `Hushed`, whose `Whisper` records
/// `Whispered` and declares `Hushed`.
fn quiet(model: ModelSpec) -> ModelSpec {
    model.aggregate(
        AggregateSpec::new(
            "Quiet",
            msg("Count", "", 0),
            |_: &mut Val, _: &Val, _: &_| Ok(()),
        )
        .events(["Hushed"])
        .command(recording("Whisper", "Whispered").events(["Hushed"])),
    )
}

/// What answers an undeclared decision, the model it answers in (`more` of
/// `declaring`), what runs on it, the reason it fails with, and the events
/// each stream it touched holds after.
type Row = (
    &'static str,
    Box<dyn FnOnce(ModelSpec) -> ModelSpec>,
    DynScenario,
    String,
    Vec<(StreamRef, Vec<&'static str>)>,
);

#[test]
fn an_undeclared_decision_fails_what_sent_the_command_and_commits_nothing() {
    let shout = "DefinitionError: Counter.decide.Shout returned 'Loud', which Shout does not declare in events";
    let move_loud = "When: DefinitionError: Move.decide.Move returned 'Loud', which Move does not declare in events";
    let when = |command, id, n| DynScenario::new().when(msg(command, id, n));
    let rows: Vec<Row> = vec![
        (
            // `Counter` declares `Loud`; `Shout` does not.
            "an event of a command",
            Box::new(|model| model),
            when("Shout", "c-1", 1),
            format!("When: {shout}"),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            "a rejection of a command",
            Box::new(|model| model),
            when("Grumble", "c-1", 0),
            "When: DefinitionError: Counter.decide.Grumble returned 'NotPositive', which Grumble does not declare in rejects".to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            // Neither `Whisper` nor `Quiet` declares `Whispered`: the command's
            // declaration is judged first, as upstream's Kernel judges before it commits.
            "a command, before its aggregate",
            Box::new(quiet),
            when("Whisper", "q-1", 1),
            "When: DefinitionError: Quiet.decide.Whisper returned 'Whispered', which Whisper does not declare in events".to_string(),
            vec![(StreamRef::aggregate("Quiet", "q-1"), vec![])],
        ),
        (
            "a policy's command",
            Box::new(shouting),
            when("Add", "c-1", 1).then(&counter(), [msg("Added", "c-1", 1)]),
            format!(
                "a policy or projection failed: policy Shouting ← Added (Counter/c-1#1) died: {shout}"
            ),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec!["Added"])],
        ),
        (
            "an event of a decision",
            move_answering(|recording| {
                recording.record(0, msg("Added", "c-1", 1)).unwrap();
                recording.record(0, msg("Loud", "c-1", 2)).unwrap();
            }),
            when("Move", "", 1),
            move_loud.to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            "a rejection of a decision",
            move_answering(|_| {}),
            when("Move", "", 11),
            "When: DefinitionError: Move.decide.Move returned 'TooLarge', which Move does not declare in rejects".to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            // What a decision answers is judged in the order it answers it.
            "an unread event, then an undeclared one",
            move_answering(|recording| {
                recording.stray("Added");
                recording.record(0, msg("Loud", "c-1", 2)).unwrap();
            }),
            when("Move", "", 1),
            "When: DefinitionError: Move returned Added, which is not an event recorded with a read instance's `record`".to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
        (
            "an undeclared event, then an unread one",
            move_answering(|recording| {
                recording.record(0, msg("Loud", "c-1", 2)).unwrap();
                recording.stray("Added");
            }),
            when("Move", "", 1),
            move_loud.to_string(),
            vec![(StreamRef::aggregate("Counter", "c-1"), vec![])],
        ),
    ];
    for (answers, more, scenario, reason, streams) in rows {
        let failed = match scenario.outcome(&Story::new(model(more))) {
            Err(Halt::Failed(failure)) => failure,
            other => panic!("{answers}: expected the story to fail, got {other:?}"),
        };
        assert_eq!(failed.reason(), reason, "{answers}");
        assert_eq!(touched(&failed), streams, "{answers}");
    }
}

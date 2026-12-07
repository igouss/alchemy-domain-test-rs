//! Sealed values in a model defined at run time: a command is sealed as it
//! arrives, and a plain value anywhere else (an event, history, a rewrite,
//! a roll-up, a view's emission, a projection's entry) is never stored.

use super::{
    Copier, Diary, copying_with, diaries, diary, msg, plain_note, sealed_note, touched, wrote,
};
use alchemy_domain_test::dynamic::{
    BatchVal, CompactionHandler, CompactionSpec, DecisionSpec, DynScenario, Fault, Halt, ModelSpec,
    Name, Origin, PolicyHandler, PolicySourceSpec, PolicySpec, RewriteSpec, StreamRef, Val,
    ViewSourceSpec, ViewSpec,
};
use alchemy_domain_test::effects::Effects;
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::vault::Sealed;
use std::rc::Rc;

const NEVER_SEALED: &str = "Unsealed: Wrote holds a value for d-1 that was never sealed: seal it with the Vault, or send it in a command";

#[test]
fn a_command_built_at_run_time_is_sealed_as_it_arrives() {
    DynScenario::new()
        .when(Val::new(Diary::Write {
            id: "d-1".to_string(),
            note: Some(plain_note()),
        }))
        .then(&diary(), [wrote(sealed_note())])
        .outcome(&diaries(|model| model))
        .unwrap_or_else(|halt| panic!("{halt:?}"));
}

fn leak() -> Val {
    Val::new(Diary::Leak {
        id: "d-1".to_string(),
    })
}

/// A policy that sends `Leak` for every diary event.
fn leaking(model: ModelSpec) -> ModelSpec {
    let leaking: PolicyHandler = Rc::new(|_, cx: Effects, _| {
        Box::pin(async move {
            drop(cx.send_val(leak()).await);
        })
    });
    model.policy(
        PolicySpec::new("Leaking", move |_| Ok(leaking.clone())).source(PolicySourceSpec::new(
            Origin::Aggregate(Name::from("Diary")),
        )),
    )
}

/// A decision that reads two diaries, and records a sealed note on the
/// first and a plain one on the second.
fn both(model: ModelSpec) -> ModelSpec {
    model.decision(
        DecisionSpec::new(
            "Both",
            "Both",
            |_: &Val| {
                Ok(vec![
                    (Name::from("Diary"), "d-0".to_string()),
                    (Name::from("Diary"), "d-1".to_string()),
                ])
            },
            |recording, _: &Val, _: &_| {
                recording.record(0, wrote(sealed_note()))?;
                recording.record(1, wrote(plain_note()))?;
                Ok(Ok(()))
            },
            |_: &[_], _: &[Val], _: &Val| Ok(Val::unit()),
        )
        .reads_aggregate("Diary"),
    )
}

/// Rolls a diary up into one note, still plain.
struct PlainRollup;

impl CompactionHandler for PlainRollup {
    fn rollup(&self, _: &Val, _: &str, _: u64) -> Result<Vec<Val>, Fault> {
        Ok(vec![wrote(plain_note())])
    }
    fn archive(&self, _: &BatchVal<'_>) -> Result<(), Defect> {
        panic!("a roll-up that holds a plain value archives nothing")
    }
}

/// `Diary` with a `Copier` that appends `appends` and replaces with
/// `replaces`, following `Reword`.
fn copying(
    appends: Sealed<String>,
    replaces: Sealed<String>,
) -> Box<dyn FnOnce(ModelSpec) -> ModelSpec> {
    Box::new(copying_with(move || Copier {
        appends: appends.clone(),
        replaces: replaces.clone(),
        follows: true,
    }))
}

/// A rewrite `Expose` that stores each event as a plain note.
fn exposing(model: ModelSpec) -> ModelSpec {
    model.rewrite(
        RewriteSpec::new("Expose", "Diary")
            .event(|_: &Val, _: &Val, _: &_| Ok(Ok(Some(wrote(plain_note()))))),
    )
}

/// A compaction `Squash` that rolls a diary up with `PlainRollup`.
fn squashing(model: ModelSpec) -> ModelSpec {
    model.compaction(CompactionSpec::new("Squash", "Diary", |_| {
        Ok(Rc::new(PlainRollup))
    }))
}

/// A view `Echo` that emits a plain note for every diary event.
fn echoing(model: ModelSpec) -> ModelSpec {
    model.view(
        ViewSpec::new("Echo").events(["Wrote"]).source(
            ViewSourceSpec::new(Origin::Aggregate(Name::from("Diary")))
                .emit(|_, _: &Val, _: &Val| Ok(vec![wrote(plain_note())])),
        ),
    )
}

/// What holds a plain value, the model that stores it, what runs on it,
/// what its failure's reason says before `NEVER_SEALED`, and the events
/// each stream it touched holds after.
type Row = (
    &'static str,
    Box<dyn FnOnce(ModelSpec) -> ModelSpec>,
    DynScenario,
    &'static str,
    Vec<(StreamRef, Vec<&'static str>)>,
);

#[test]
fn a_plain_value_anywhere_but_a_command_is_never_stored() {
    let given = || DynScenario::new().given(&diary(), [wrote(sealed_note())]);
    let id = || "d-1".to_string();
    let written = DynScenario::new()
        .when(Val::new(Diary::Write {
            id: id(),
            note: None,
        }))
        .then(
            &diary(),
            [Val::new(Diary::Wrote {
                id: id(),
                note: None,
            })],
        );
    let rows: Vec<Row> = vec![
        (
            "a command's event",
            Box::new(|model| model),
            DynScenario::new().when(leak()),
            "When",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec![])],
        ),
        (
            "history",
            Box::new(|model| model),
            DynScenario::new().given(&diary(), [wrote(sealed_note()), wrote(plain_note())]),
            "Given",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec![])],
        ),
        (
            "the event of a policy's command",
            Box::new(leaking),
            written,
            "a policy or projection failed: policy Leaking ← Wrote (Diary/d-1#1) died",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
        (
            "a decision's second event",
            Box::new(both),
            DynScenario::new().when(msg("Both", "", 0)),
            "When",
            vec![
                (StreamRef::aggregate("Diary", "d-0"), vec![]),
                (StreamRef::aggregate("Diary", "d-1"), vec![]),
            ],
        ),
        (
            "a rewritten event",
            Box::new(exposing),
            given().rewrite(&diary(), "Expose", Val::unit()),
            "Rewrite",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
        (
            "a roll-up",
            Box::new(squashing),
            given().compact(&diary(), "Squash"),
            "Compact",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
        (
            "a view's emission",
            Box::new(echoing),
            given(),
            "a policy or projection failed",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
        (
            "a projection's appended entry",
            copying(plain_note(), sealed_note()),
            given(),
            "a policy or projection failed: projection Copier ← Wrote (Diary/d-1#1) died",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
        (
            "a projection's replaced entry",
            copying(sealed_note(), plain_note()),
            given().rewrite(&diary(), "Reword", Val::unit()),
            "a policy or projection failed: projection Copier ← rewritten Wrote (Diary/d-1#1) died",
            vec![(StreamRef::aggregate("Diary", "d-1"), vec!["Wrote"])],
        ),
    ];
    for (holds, more, scenario, before, streams) in rows {
        let failed = match scenario.outcome(&diaries(more)) {
            Err(Halt::Failed(failure)) => failure,
            other => panic!("{holds}: expected the story to fail, got {other:?}"),
        };
        assert_eq!(
            failed.reason(),
            format!("{before}: {NEVER_SEALED}"),
            "{holds}"
        );
        assert_eq!(touched(&failed), streams, "{holds}");
    }
}

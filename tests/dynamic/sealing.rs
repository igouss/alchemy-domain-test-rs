//! Sealed values in a model defined at run time: a command is sealed as it
//! arrives, and a plain value anywhere else (an event, history, a rewrite,
//! a roll-up, a view's emission, a projection's entry) is never stored.

use super::{
    Copier, Diary, copying_with, diaries, diary, msg, plain_note, sealed_note, touched, wrote,
};
use alchemy_domain_test::dynamic::{
    BatchVal, CompactionHandler, CompactionSpec, DecisionSpec, DynEffects, DynScenario, Fault,
    Halt, ModelSpec, Name, Origin, PolicyHandler, PolicySourceSpec, PolicySpec, RewriteSpec, Val,
    ViewSourceSpec, ViewSpec,
};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::story::StoryFailure;
use alchemy_domain_test::vault::Sealed;
use std::rc::Rc;

const NEVER_SEALED: &str = "Unsealed: Wrote holds a value for d-1 that was never sealed: seal it with the Vault, or send it in a command";

fn diary_failure(more: impl FnOnce(ModelSpec) -> ModelSpec, scenario: DynScenario) -> StoryFailure {
    match scenario.outcome(&diaries(more)) {
        Err(Halt::Failed(failure)) => failure,
        other => panic!("expected the story to fail, got {other:?}"),
    }
}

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

#[test]
fn a_command_whose_event_holds_a_plain_value_fails_its_step() {
    let failed = diary_failure(
        |model| model,
        DynScenario::new().when(Val::new(Diary::Leak {
            id: "d-1".to_string(),
        })),
    );
    assert_eq!(failed.reason(), format!("When: {NEVER_SEALED}"));
    assert_eq!(touched(&failed), [("Diary/d-1", vec![])]);
}

#[test]
fn history_that_holds_a_plain_value_fails_the_given_at_run_time() {
    let failed = diary_failure(
        |model| model,
        DynScenario::new().given(&diary(), [wrote(sealed_note()), wrote(plain_note())]),
    );
    assert_eq!(failed.reason(), format!("Given: {NEVER_SEALED}"));
    assert_eq!(touched(&failed), [("Diary/d-1", vec![])]);
}

#[test]
fn a_policy_whose_command_records_a_plain_value_dies() {
    let leaking: PolicyHandler = Rc::new(|_, cx: alchemy_domain_test::effects::Effects, _| {
        Box::pin(async move {
            let leak = Val::new(Diary::Leak {
                id: "d-1".to_string(),
            });
            drop(cx.send_val(leak).await);
        })
    });
    let failed = diary_failure(
        |model| {
            model.policy(
                PolicySpec::new("Leaking", move |_| Ok(leaking.clone())).source(
                    PolicySourceSpec::new(Origin::Aggregate(Name::from("Diary"))),
                ),
            )
        },
        DynScenario::new()
            .when(Val::new(Diary::Write {
                id: "d-1".to_string(),
                note: None,
            }))
            .then(
                &diary(),
                [Val::new(Diary::Wrote {
                    id: "d-1".to_string(),
                    note: None,
                })],
            ),
    );
    assert_eq!(
        failed.reason(),
        format!(
            "a policy or projection failed: policy Leaking ← Wrote (Diary/d-1#1) died: {NEVER_SEALED}"
        )
    );
}

#[test]
fn a_decision_whose_event_holds_a_plain_value_commits_nothing() {
    // It reads two diaries, and records a sealed note on the first and a
    // plain one on the second: neither commits.
    let both = DecisionSpec::new(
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
    .reads_aggregate("Diary");
    let failed = diary_failure(
        |model| model.decision(both),
        DynScenario::new().when(msg("Both", "", 0)),
    );
    assert_eq!(failed.reason(), format!("When: {NEVER_SEALED}"));
    assert_eq!(
        touched(&failed),
        [("Diary/d-0", vec![]), ("Diary/d-1", vec![])]
    );
}

#[test]
fn a_rewrite_that_stores_a_plain_value_changes_nothing() {
    let failed = diary_failure(
        |model| {
            model.rewrite(
                RewriteSpec::new("Expose", "Diary")
                    .event(|_: &Val, _: &Val, _: &_| Ok(Ok(Some(wrote(plain_note()))))),
            )
        },
        DynScenario::new()
            .given(&diary(), [wrote(sealed_note())])
            .rewrite(&diary(), "Expose", Val::unit()),
    );
    assert_eq!(failed.reason(), format!("Rewrite: {NEVER_SEALED}"));
    assert_eq!(touched(&failed), [("Diary/d-1", vec!["Wrote"])]);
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

#[test]
fn a_roll_up_that_holds_a_plain_value_compacts_nothing() {
    let failed = diary_failure(
        |model| {
            model.compaction(CompactionSpec::new("Squash", "Diary", |_| {
                Ok(Rc::new(PlainRollup))
            }))
        },
        DynScenario::new()
            .given(&diary(), [wrote(sealed_note())])
            .compact(&diary(), "Squash"),
    );
    assert_eq!(failed.reason(), format!("Compact: {NEVER_SEALED}"));
    assert_eq!(touched(&failed), [("Diary/d-1", vec!["Wrote"])]);
}

#[test]
fn a_view_that_emits_a_plain_value_fails() {
    let failed = diary_failure(
        |model| {
            model.view(
                ViewSpec::new("Echo").events(["Wrote"]).source(
                    ViewSourceSpec::new(Origin::Aggregate(Name::from("Diary")))
                        .emit(|_, _: &Val, _: &Val| Ok(vec![wrote(plain_note())])),
                ),
            )
        },
        DynScenario::new().given(&diary(), [wrote(sealed_note())]),
    );
    assert_eq!(
        failed.reason(),
        format!("a policy or projection failed: {NEVER_SEALED}")
    );
}

/// `Diary` with a `Copier` that appends `appends` and replaces with
/// `replaces`, following `Reword`.
fn copying(
    appends: Sealed<String>,
    replaces: Sealed<String>,
) -> impl FnOnce(ModelSpec) -> ModelSpec {
    copying_with(move || Copier {
        appends: appends.clone(),
        replaces: replaces.clone(),
        follows: true,
    })
}

#[test]
fn a_projection_that_appends_a_plain_value_dies() {
    let failed = diary_failure(
        copying(plain_note(), sealed_note()),
        DynScenario::new().given(&diary(), [wrote(sealed_note())]),
    );
    assert_eq!(
        failed.reason(),
        format!(
            "a policy or projection failed: projection Copier ← Wrote (Diary/d-1#1) died: {NEVER_SEALED}"
        )
    );
}

#[test]
fn a_projection_that_replaces_an_entry_with_a_plain_value_dies() {
    let failed = diary_failure(
        copying(sealed_note(), plain_note()),
        DynScenario::new()
            .given(&diary(), [wrote(sealed_note())])
            .rewrite(&diary(), "Reword", Val::unit()),
    );
    assert_eq!(
        failed.reason(),
        format!(
            "a policy or projection failed: projection Copier ← rewritten Wrote (Diary/d-1#1) died: {NEVER_SEALED}"
        )
    );
}

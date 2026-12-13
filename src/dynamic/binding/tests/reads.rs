//! A read by name of a block the model holds typed, or does not hold at all, dies at the read:
//! the policy that reads it fails the story.

use crate::block::StreamRef;
use crate::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Fold, Folds, Handles, InMemory, Message,
    Model, Policy, Reacts, Story, Trigger, View, story,
};

#[derive(Clone, Debug, PartialEq, Message)]
enum TallyEvent {
    Bumped,
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct Tallied(i64);

/// A typed aggregate, read by its name.
#[derive(Block)]
struct Tally;

impl Aggregate for Tally {
    type State = Tallied;
    type Event = TallyEvent;
    type Commands = Bump;
    fn evolve(state: Tallied, _: &TallyEvent, _: &Envelope<'_>) -> Tallied {
        Tallied(state.0 + 1)
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = &'static str)]
struct Bump(&'static str);

impl Handles<Bump> for Tally {
    fn target(bump: &Bump) -> String {
        bump.0.into()
    }
    fn decide(_: &Tallied, _: &Bump, _: &Cx<'_>) -> Result<Vec<TallyEvent>, &'static str> {
        Ok(vec![TallyEvent::Bumped])
    }
    fn reply(_: &Tallied, _: &Bump) {}
}

/// A typed view of the tally, read by its name.
#[derive(View)]
#[view(state = Tallied, sources(Tally))]
struct Tallies;

impl Folds<Tally> for Tallies {
    fn fold(tallied: Tallied, _: &Fold<'_, Tally>) -> Tallied {
        tallied
    }
}

/// What a read by name names: a block the model holds typed, or one it does not have.
#[derive(Clone, Copy, Debug)]
enum ByName {
    TypedAggregate,
    TypedView,
    NoAggregate,
    NoView,
}

/// Reads by name on each bump, and dies if it finds anything there.
#[derive(Debug, Policy)]
#[policy(sources(Tally))]
struct ReadsByName(ByName);

impl Reacts<Tally> for ReadsByName {
    async fn react(&self, cx: Effects, trigger: Trigger<Tally>) {
        let id = trigger.source.id();
        let found = match self.0 {
            ByName::TypedAggregate => cx
                .state_of(&StreamRef::aggregate("Tally", id))
                .await
                .downcast_ref::<Tallied>()
                .is_some(),
            ByName::TypedView => cx.view_of(&"Tallies".into(), id).await.is_some(),
            ByName::NoAggregate => cx
                .state_of(&StreamRef::aggregate("Vault", id))
                .await
                .downcast_ref::<Tallied>()
                .is_some(),
            ByName::NoView => cx.view_of(&"Nowhere".into(), id).await.is_some(),
        };
        if found {
            cx.defect::<()>(format!("found what {:?} names", self.0)).await;
        }
    }
}

#[test]
#[story]
fn a_read_by_name_of_what_the_model_does_not_hold_by_name_dies_of_it() {
    let reads = [
        (ByName::TypedAggregate, "the model Reads has an aggregate Tally of another type"),
        (ByName::TypedView, "the model Reads has a view Tallies of another type"),
        (ByName::NoAggregate, "the model Reads has no aggregate Vault"),
        (ByName::NoView, "the model Reads has no view Nowhere"),
    ];
    for (read, why) in reads {
        let model = Model::builder("Reads")
            .aggregate(Tally)
            .view(Tallies)
            .policy(move |_| ReadsByName(read))
            .build()
            .expect("the model is well defined");
        let bumped = Story::new().when(Bump("t-1")).then(&Tally::at("t-1"), [TallyEvent::Bumped]);
        let failed = bumped.outcome_on(&InMemory::new(model)).expect_err("the policy dies");
        assert_eq!(
            failed.reason(),
            format!(
                "a policy or projection failed: policy ReadsByName ← Bumped (Tally/t-1#1) died: {why}"
            ),
            "{read:?}"
        );
    }
}

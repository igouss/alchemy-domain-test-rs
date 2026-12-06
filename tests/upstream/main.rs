//! Upstream's Verify tests (`packages/domain/test/*.test.ts`) that are about
//! what `Verify` finds and reports, mirrored on the library's search: one
//! module per upstream file, each test naming the one it mirrors. The tests
//! that need the prover are in `prove/tests/upstream/`, under the same module
//! names. Upstream's explorer picks each command's input and each answer of
//! an external system itself; here they are given (`commands`, `answers`).
//! The chores `verify` and `eventually` share are here
//! (`test/fixtures/Chore.model.ts`).

mod eventually;
mod relation;
mod verify;
mod walks;

use alchemy_domain_test::effects::Due;
use alchemy_domain_test::model::World;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::{Report, RuleId, RuleKind, Standing};
use std::time::Duration;

/// Each rule of a report: its id, kind and standing.
fn standings(report: &Report) -> Vec<(RuleId, RuleKind, Standing)> {
    (report.rules.iter())
        .map(|rule| (rule.id.clone(), rule.kind, rule.standing))
        .collect()
}

// ------------------------------------------------------------ chores

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub enum ChoreState {
    #[default]
    New,
    Started {
        nudged: bool,
    },
    Dropped,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum ChoreEvent {
    ChoreStarted,
    ChoreNudged,
    ChoreDropped,
}

/// A chore: started, nudged, then dropped.
#[derive(Debug)]
pub struct Chore;

impl Aggregate for Chore {
    const NAME: &'static str = "Chore";
    type State = ChoreState;
    type Event = ChoreEvent;
    type Commands = (Start, Nudge, Drop);
    fn evolve(_: ChoreState, event: &ChoreEvent, _: &Envelope<'_>) -> ChoreState {
        match event {
            ChoreEvent::ChoreStarted => ChoreState::Started { nudged: false },
            ChoreEvent::ChoreNudged => ChoreState::Started { nudged: true },
            ChoreEvent::ChoreDropped => ChoreState::Dropped,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct AlreadyStarted;

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Start {
    pub id: String,
}

impl Command for Start {
    const NAME: &'static str = "Start";
    type Rejection = AlreadyStarted;
    type Reply = ();
}

impl Handles<Start> for Chore {
    fn target(command: &Start) -> String {
        command.id.clone()
    }
    fn decide(
        chore: &ChoreState,
        _: &Start,
        _: &Cx<'_>,
    ) -> Result<Vec<ChoreEvent>, AlreadyStarted> {
        match chore {
            ChoreState::New => Ok(vec![ChoreEvent::ChoreStarted]),
            _ => Err(AlreadyStarted),
        }
    }
    fn reply(_: &ChoreState, _: &Start) {}
}

/// Remind whoever started the chore. It stays started, and one that is not
/// started records nothing.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Nudge {
    pub id: String,
}

impl Command for Nudge {
    const NAME: &'static str = "Nudge";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Nudge> for Chore {
    fn target(command: &Nudge) -> String {
        command.id.clone()
    }
    fn decide(chore: &ChoreState, _: &Nudge, _: &Cx<'_>) -> Result<Vec<ChoreEvent>, Never> {
        Ok(match chore {
            ChoreState::Started { .. } => vec![ChoreEvent::ChoreNudged],
            _ => Vec::new(),
        })
    }
    fn reply(_: &ChoreState, _: &Nudge) {}
}

/// Give the chore up. One that is not started records nothing.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Drop {
    pub id: String,
}

impl Command for Drop {
    const NAME: &'static str = "Drop";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Drop> for Chore {
    fn target(command: &Drop) -> String {
        command.id.clone()
    }
    fn decide(chore: &ChoreState, _: &Drop, _: &Cx<'_>) -> Result<Vec<ChoreEvent>, Never> {
        Ok(match chore {
            ChoreState::Started { .. } => vec![ChoreEvent::ChoreDropped],
            _ => Vec::new(),
        })
    }
    fn reply(_: &ChoreState, _: &Drop) {}
}

/// Whenever a chore starts, nudge it in an hour.
#[derive(Debug, Default)]
pub struct Reminder;

impl Policy for Reminder {
    const NAME: &'static str = "Reminder";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Chore>();
    }
}

impl Reacts<Chore> for Reminder {
    fn reacts_to(event: &ChoreEvent) -> bool {
        matches!(event, ChoreEvent::ChoreStarted)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Chore>) {
        let nudge = Nudge {
            id: trigger.source.id().into(),
        };
        cx.schedule(nudge, Due::after(Duration::from_hours(1)))
            .await;
    }
}

/// Whenever a chore is nudged, drop it a day later.
#[derive(Debug, Default)]
pub struct GiveUp;

impl Policy for GiveUp {
    const NAME: &'static str = "GiveUp";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Chore>();
    }
}

impl Reacts<Chore> for GiveUp {
    fn reacts_to(event: &ChoreEvent) -> bool {
        matches!(event, ChoreEvent::ChoreNudged)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Chore>) {
        let drop = Drop {
            id: trigger.source.id().into(),
        };
        cx.schedule(drop, Due::after(Duration::from_hours(24)))
            .await;
    }
}

fn every_chore_is_dropped(chores: &World<'_>) -> bool {
    (chores.instances::<Chore>()).all(|(_, chore)| *chore == ChoreState::Dropped)
}

/// Chores nobody finishes. A started chore is nudged after an hour and
/// dropped a day after that, so every chore ends dropped: that is true only
/// in the end, and false at every moment before it.
fn chores() -> Story {
    Story::new(
        Model::builder("Chores")
            .aggregate::<Chore>()
            .policy::<Reminder>()
            .policy::<GiveUp>()
            .eventually("EveryChoreIsDropped", every_chore_is_dropped)
            .build()
            .expect("the chores are well defined"),
    )
}

/// The same chores, where nobody gives one up: a started chore is nudged
/// and stays started.
fn lingering() -> Story {
    Story::new(
        Model::builder("Lingering")
            .aggregate::<Chore>()
            .policy::<Reminder>()
            .eventually("EveryChoreIsDropped", every_chore_is_dropped)
            .build()
            .expect("the chores are well defined"),
    )
}

/// The one command a caller sends the chores (upstream's `ChoresApi`).
fn start() -> alchemy_domain_test::verify::Action {
    act(Start { id: "c-1".into() })
}

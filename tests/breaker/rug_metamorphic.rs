//! Rug #4: Checkpoint / compaction / rewrite / vault-shred metamorphic replay equivalence.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Exit, Fold, Folds, Handles, InMemory, Message, Model,
    Story, View,
};
use proptest::prelude::*;
use std::convert::Infallible;

#[derive(Debug, Block)]
struct VaultLedger;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct VlState {
    total: i64,
    note: Option<Sealed<String>>,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum VlEvent {
    Added { amount: i64, note: Option<Sealed<String>> },
    Snapshotted { total: i64, note: Option<Sealed<String>> },
}

impl Aggregate for VaultLedger {
    type State = VlState;
    type Event = VlEvent;
    type Commands = AddEntry;
    fn evolve(s: VlState, e: &VlEvent, _: &Envelope<'_>) -> VlState {
        match e {
            VlEvent::Added { amount, note } => {
                VlState { total: s.total + amount, note: note.clone().or(s.note) }
            }
            VlEvent::Snapshotted { total, note } => VlState { total: *total, note: note.clone() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct AddEntry {
    id: String,
    amount: i64,
    note: Option<Sealed<String>>,
}

impl Handles<AddEntry> for VaultLedger {
    fn target(c: &AddEntry) -> String {
        c.id.clone()
    }
    fn decide(_: &VlState, c: &AddEntry, _: &Cx<'_>) -> Result<Vec<VlEvent>, Infallible> {
        Ok(vec![VlEvent::Added { amount: c.amount, note: c.note.clone() }])
    }
}

#[derive(Debug, Block)]
struct SnapVl;
impl Compaction for SnapVl {
    type Aggregate = VaultLedger;
    fn rollup(s: &VlState, _: &str, _: u64) -> Vec<VlEvent> {
        vec![VlEvent::Snapshotted { total: s.total, note: s.note.clone() }]
    }
}
impl Compacts<SnapVl> for SnapVl {}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DoubleAmounts;
impl Rewrite for DoubleAmounts {
    type Aggregate = VaultLedger;
    fn event(&self, e: &VlEvent, _: &Envelope<'_>) -> Option<VlEvent> {
        Some(match e {
            VlEvent::Added { amount, note } => {
                VlEvent::Added { amount: amount * 2, note: note.clone() }
            }
            VlEvent::Snapshotted { total, note } => {
                VlEvent::Snapshotted { total: total * 2, note: note.clone() }
            }
        })
    }
}

#[derive(Debug, View)]
#[view(sources(VaultLedger), state = i64)]
struct VlTotal;
impl Folds<VaultLedger> for VlTotal {
    fn fold(s: i64, f: &Fold<'_, VaultLedger>) -> i64 {
        match f.event {
            VlEvent::Added { amount, .. } => s + amount,
            VlEvent::Snapshotted { total, .. } => *total,
        }
    }
}

#[derive(Query)]
#[query(output = Option<String>)]
struct OpenNote;
impl Answers<OpenNote> for OpenNote {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Option<String>, Infallible> {
        let opened = ask.world().state(VaultLedger::at("a")).note.and_then(|s| ask.open(&s));
        Exit::Success(opened)
    }
}

fn build_model() -> Model {
    Model::builder("MetaM")
        .aggregate(VaultLedger)
        .view(VlTotal)
        .query(OpenNote, |_| OpenNote)
        .rewrite::<DoubleAmounts>()
        .compaction(SnapVl, |_| SnapVl)
        .build()
        .unwrap()
}

#[derive(Clone, Debug)]
struct StepCmd {
    amount: i64,
    note: Option<String>,
}

fn arb_step() -> impl Strategy<Value = StepCmd> {
    (-20i64..=20, proptest::option::of("[a-z]{1,6}"))
        .prop_map(|(amount, note)| StepCmd { amount, note })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 120, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn prop_checkpoint_compact_rewrite_replay_equivalence(
        prefix in prop::collection::vec(arb_step(), 1..=6),
        suffix in prop::collection::vec(arb_step(), 0..=5),
        do_rewrite in any::<bool>(),
        do_compact in any::<bool>(),
        shred_mode in 0u8..=2,
    ) {
        let live = Host::builder(build_model()).build().unwrap();
        let make_cmd = |step: &StepCmd| AddEntry {
            id: "a".into(),
            amount: step.amount,
            note: step.note.as_ref().map(|n| Sealed::plain("alice", n.clone())),
        };
        for step in &prefix {
            live.send(make_cmd(step)).unwrap();
        }
        if do_rewrite {
            live.rewrite(VaultLedger::at("a"), DoubleAmounts).unwrap();
        }
        if do_compact {
            live.compact(VaultLedger::at("a"), SnapVl).unwrap();
        }
        if shred_mode == 1 {
            live.shred("alice").unwrap();
        } else if shred_mode == 2 {
            live.shred_for_reuse("alice").unwrap();
        }
        let persisted: Vec<VlEvent> = live
            .events(VaultLedger::at("a"))
            .unwrap()
            .into_iter()
            .map(|stored| stored.event)
            .collect();

        if shred_mode == 1 {
            // Permanent shred refuses new plaintext for alice.
            let refused = live.send(AddEntry {
                id: "a".into(),
                amount: 1,
                note: Some(Sealed::plain("alice", "blocked")),
            });
            prop_assert!(refused.is_err());
            prop_assert_eq!(live.query(OpenNote, ()).unwrap(), None);
            return Ok(());
        }

        for step in &suffix {
            live.send(make_cmd(step)).unwrap();
        }
        block_on(live.settle()).unwrap();

        let live_state = live.state(VaultLedger::at("a")).unwrap();
        let live_view = live.view(VlTotal, "a").unwrap();
        let live_note = live.query(OpenNote, ()).unwrap();

        // Replay persisted post-checkpoint history + suffix inside a fresh Story.
        let mut story = Story::new().given(VaultLedger::at("a"), persisted);
        if shred_mode == 2 {
            story = story.shred_for_reuse("alice");
        }
        let mut expected_events = Vec::new();
        for step in &suffix {
            let cmd = AddEntry {
                id: "a".into(),
                amount: step.amount,
                note: step.note.as_ref().map(|n| Sealed::plain("alice", n.clone())),
            };
            let sealed_note = step.note.as_ref().map(|n| {
                let s = Sealed::in_test("alice", n.clone());
                if shred_mode == 2 { s.reused(1) } else { s }
            });
            expected_events.push(VlEvent::Added { amount: step.amount, note: sealed_note });
            story = story.when(cmd).replied(());
        }
        story = story.then(VaultLedger::at("a"), expected_events);
        story = story.state(VaultLedger::at("a"), live_state);
        if let Some(total) = live_view {
            story = story.view(VlTotal, "a", total);
        }
        if shred_mode == 0 {
            story = story.query(OpenNote, (), live_note);
        }
        story.check_on(&InMemory::new(build_model()));
    }
}

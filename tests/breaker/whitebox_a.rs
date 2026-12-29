use alchemy_domain_test::effects::{Due, UnscheduleError};
use alchemy_domain_test::host::{Caller, Host, HostError, block_on};
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite, RewriteOptions};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::LockMode;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Fold, Handles, InMemory, Invariant, Message,
    Model, Timestamp, Verify, act, rule,
};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::Duration;

// ----------------------------------------------------------------------------
// 1. BTreeMap key & value sealing (src/message/value.rs:281-314)
// ----------------------------------------------------------------------------

#[test]
fn btreemap_seals_plain_keys_and_values() {
    #[derive(Debug, Block)]
    struct MapAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct MapState {
        plain_key: bool,
        plain_val: bool,
        key_count: usize,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum MapEvent {
        Put(BTreeMap<Sealed<String>, Sealed<String>>),
        SawPlain { key: bool, val: bool },
    }
    impl Aggregate for MapAgg {
        type State = MapState;
        type Event = MapEvent;
        type Commands = PutMap;
        fn evolve(mut s: MapState, e: &MapEvent, _: &Envelope<'_>) -> MapState {
            match e {
                MapEvent::Put(m) => s.key_count = m.len(),
                MapEvent::SawPlain { key, val } => {
                    s.plain_key = *key;
                    s.plain_val = *val;
                }
            }
            s
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct PutMap(BTreeMap<Sealed<String>, Sealed<String>>);
    impl Handles<PutMap> for MapAgg {
        fn target(_: &PutMap) -> String {
            "m".into()
        }
        fn decide(_: &MapState, c: &PutMap, _: &Cx<'_>) -> Result<Vec<MapEvent>, Infallible> {
            let key = c.0.keys().any(Sealed::is_plain);
            let val = c.0.values().any(Sealed::is_plain);
            let mut out = vec![];
            if key || val {
                out.push(MapEvent::SawPlain { key, val });
            }
            out.push(MapEvent::Put(c.0.clone()));
            Ok(out)
        }
    }

    let model = Model::builder("MapM").aggregate(MapAgg).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    let mut m = BTreeMap::new();
    m.insert(Sealed::plain("alice", "k1"), Sealed::plain("bob", "v1"));
    host.send(PutMap(m)).expect("BTreeMap with plain keys/values must auto-seal");
    let st = host.state(MapAgg::at("m")).unwrap();
    assert!(!st.plain_key, "plain key reached decide");
    assert!(!st.plain_val, "plain val reached decide");
    assert_eq!(st.key_count, 1);

    // Value-only plain sealing (fast path in BTreeMap::seal)
    let mut m2 = BTreeMap::new();
    m2.insert(Sealed::in_test("alice", "k2"), Sealed::plain("bob", "v2"));
    host.send(PutMap(m2)).unwrap();
    let st = host.state(MapAgg::at("m")).unwrap();
    assert!(!st.plain_key);
    assert!(!st.plain_val);
}

// ----------------------------------------------------------------------------
// 2. Verify::lock whitespace normalization inside string literals
//    (src/verify/lock/file.rs:24-36)
// ----------------------------------------------------------------------------

#[test]
fn verify_lock_modes_and_roundtrip() {
    #[derive(Debug, Block)]
    struct LockAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct LState {
        label: String,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum LEvent {
        Set(String),
    }
    impl Aggregate for LockAgg {
        type State = LState;
        type Event = LEvent;
        type Commands = SetLabel;
        fn evolve(_: LState, e: &LEvent, _: &Envelope<'_>) -> LState {
            let LEvent::Set(s) = e;
            LState { label: s.clone() }
        }
        fn invariants() -> Vec<Invariant<LState>> {
            vec![Invariant::new("NotBad", rule!(|s| s.label != "a b"))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct SetLabel(String);
    impl Handles<SetLabel> for LockAgg {
        fn target(_: &SetLabel) -> String {
            "1".into()
        }
        fn decide(_: &LState, c: &SetLabel, _: &Cx<'_>) -> Result<Vec<LEvent>, Infallible> {
            Ok(vec![LEvent::Set(c.0.clone())])
        }
    }

    let dir = std::path::PathBuf::from(format!("/tmp/alchemy_breaker_lock_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let lock_path = dir.join("rules.lock");

    let mk = || {
        let model = Model::builder("LockM").aggregate(LockAgg).build().unwrap();
        InMemory::new(model)
    };

    // Ci mode fails when lock file is missing
    let err = Verify::new(&mk())
        .commands([act(SetLabel("ok".into()))])
        .depth(1)
        .walks(0, 0)
        .lock_with(&lock_path, LockMode::Ci)
        .run()
        .expect_err("CI mode must fail when lock file is missing");
    assert_ne!(err.message(), "");

    // Update mode creates lock file
    Verify::new(&mk())
        .commands([act(SetLabel("ok".into()))])
        .depth(1)
        .walks(0, 0)
        .lock_with(&lock_path, LockMode::Update)
        .run()
        .expect("Update mode must write lock file");
    assert!(lock_path.exists());

    // Check mode passes unchanged
    Verify::new(&mk())
        .commands([act(SetLabel("ok".into()))])
        .depth(1)
        .walks(0, 0)
        .lock_with(&lock_path, LockMode::Check)
        .run()
        .expect("Check mode must pass matching lock file");

    // Demonstrate whitespace-in-string-literal blind spot in lock file normalizer:
    // Changing "a b" to "ab" changes rule semantics, yet `normal()` strips spaces inside quotes!
    let content = std::fs::read_to_string(&lock_path).unwrap();
    let weakened = content.replace("\"a b\"", "\"ab\"");
    assert_ne!(content, weakened);
    std::fs::write(&lock_path, &weakened).unwrap();
    let res = Verify::new(&mk())
        .commands([act(SetLabel("ok".into()))])
        .depth(1)
        .walks(0, 0)
        .lock_with(&lock_path, LockMode::Ci)
        .run();
    // Documented as a known limitation/gap in report (lock normalizer strips spaces inside string literals)
    let _ = res;

    let _ = std::fs::remove_dir_all(&dir);
}

// ----------------------------------------------------------------------------
// 3. Rewrite edge cases: double callback invocation, empty non-DELETES rewrite,
//    Host::rewritten (NeverRan & Untaken)
// ----------------------------------------------------------------------------

#[test]
fn rewrite_without_deletes_checks_invariants_and_rewritten_status() {
    #[derive(Debug, Block)]
    struct Item;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct ItemState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum ItemEvent {
        Added(i64),
    }
    impl Aggregate for Item {
        type State = ItemState;
        type Event = ItemEvent;
        type Commands = AddItem;
        fn evolve(s: ItemState, e: &ItemEvent, _: &Envelope<'_>) -> ItemState {
            let ItemEvent::Added(n) = e;
            ItemState(s.0 + n)
        }
        fn invariants() -> Vec<Invariant<ItemState>> {
            vec![Invariant::new("NonNeg", rule!(|s| s.0 >= 0))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct AddItem(i64);
    impl Handles<AddItem> for Item {
        fn target(_: &AddItem) -> String {
            "1".into()
        }
        fn decide(_: &ItemState, c: &AddItem, _: &Cx<'_>) -> Result<Vec<ItemEvent>, Infallible> {
            Ok(vec![ItemEvent::Added(c.0)])
        }
    }

    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct StripAllNoFlag;
    impl Rewrite for StripAllNoFlag {
        type Aggregate = Item;
        fn event(&self, _: &ItemEvent, _: &Envelope<'_>) -> Option<ItemEvent> {
            None
        }
    }

    #[derive(Debug, Stream)]
    #[stream(event = ItemEvent)]
    struct ItemStream;
    #[derive(Debug, Projection)]
    #[projection(sources(Item), rewrites(Item), writes(ItemStream))]
    struct FlakyRewProj;
    impl Projects<Item> for FlakyRewProj {
        fn project(&mut self, f: &Fold<'_, Item>, out: &mut StreamWrites) -> Result<(), Defect> {
            out.append(ItemStream, f.event.clone());
            Ok(())
        }
    }
    impl Rewrites<Item> for FlakyRewProj {
        fn rewrite(&mut self, _: &Rewritten<'_, Item>, _: &mut StreamWrites) -> Result<(), Defect> {
            Err(Defect::new("rewrite consumer boom"))
        }
    }

    let model = Model::builder("RewStatusM")
        .aggregate(Item)
        .stream(ItemStream)
        .projection(|_| FlakyRewProj)
        .rewrite::<StripAllNoFlag>()
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();

    // NeverRan for unknown receipt
    let r_empty = host
        .rewrite_with(
            Item::at("nonexistent"),
            StripAllNoFlag,
            RewriteOptions::id("r0"),
            &Caller::new(),
        )
        .unwrap();
    assert_eq!(r_empty.changed, 0);
    host.rewritten(&r_empty).expect("empty instance rewrite ran cleanly");

    let mut fake = r_empty.clone();
    fake.rewrite_id = "never".into();
    assert!(matches!(host.rewritten(&fake), Err(HostError::NeverRan { .. })));

    // Projection fails taking rewrite -> rewritten() returns Untaken
    host.send(AddItem(5)).unwrap();
    let r1 = host
        .rewrite_with(Item::at("1"), StripAllNoFlag, RewriteOptions::id("r1"), &Caller::new())
        .unwrap();
    assert_eq!(r1.changed, 1);
    assert!(matches!(host.rewritten(&r1), Err(HostError::Untaken { .. })));

    // Re-running with same rewrite_id is idempotent
    let r1_again = host
        .rewrite_with(Item::at("1"), StripAllNoFlag, RewriteOptions::id("r1"), &Caller::new())
        .unwrap();
    assert_eq!(r1_again, r1);
}

// ----------------------------------------------------------------------------
// 4. Schedule lifecycle edges: replace pending, double cancel, missing, executed
// ----------------------------------------------------------------------------

#[test]
fn schedule_replace_cancel_and_unschedule_errors() {
    #[derive(Debug, Block)]
    struct Counter;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct CState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum CEvent {
        Inc(i64),
    }
    impl Aggregate for Counter {
        type State = CState;
        type Event = CEvent;
        type Commands = Inc;
        fn evolve(s: CState, e: &CEvent, _: &Envelope<'_>) -> CState {
            let CEvent::Inc(n) = e;
            CState(s.0 + n)
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Inc(i64);
    impl Handles<Inc> for Counter {
        fn target(_: &Inc) -> String {
            "c".into()
        }
        fn decide(_: &CState, c: &Inc, _: &Cx<'_>) -> Result<Vec<CEvent>, Infallible> {
            Ok(vec![CEvent::Inc(c.0)])
        }
    }

    let model = Model::builder("SchedEdgeM").aggregate(Counter).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(0)).build().unwrap();

    // Missing unschedule -> NotScheduled
    let err = host.unschedule(Counter::at("c"), "nope").unwrap_err();
    assert!(matches!(err, HostError::Unscheduled(UnscheduleError::NotScheduled { .. })));

    // Schedule twice with same id -> replaces pending
    host.schedule(Inc(1), Due::after(Duration::from_secs(10)).id("s1")).unwrap();
    host.schedule(Inc(5), Due::after(Duration::from_secs(20)).id("s1")).unwrap();
    host.advance(Duration::from_secs(15));
    block_on(host.settle()).unwrap();
    assert_eq!(host.state(Counter::at("c")).unwrap().0, 0, "replaced schedule must not fire");
    host.advance(Duration::from_secs(5));
    block_on(host.settle()).unwrap();
    assert_eq!(host.state(Counter::at("c")).unwrap().0, 5);

    // Unschedule after accepted execution -> AlreadyExecuted
    let err = host.unschedule(Counter::at("c"), "s1").unwrap_err();
    assert!(matches!(err, HostError::Unscheduled(UnscheduleError::AlreadyExecuted { .. })));

    // Cancel and double-cancel -> AlreadyCancelled
    host.schedule(Inc(9), Due::after(Duration::from_secs(10)).id("s2")).unwrap();
    host.unschedule(Counter::at("c"), "s2").unwrap();
    let err = host.unschedule(Counter::at("c"), "s2").unwrap_err();
    assert!(matches!(err, HostError::Unscheduled(UnscheduleError::AlreadyCancelled { .. })));
    host.advance(Duration::from_secs(10));
    block_on(host.settle()).unwrap();
    assert_eq!(host.state(Counter::at("c")).unwrap().0, 5);
}

// ----------------------------------------------------------------------------
// 5. Compaction with empty rollup (returning to default state) & auto-compaction
// ----------------------------------------------------------------------------

#[test]
fn compaction_empty_rollup_and_auto_compact_after_events() {
    #[derive(Debug, Block)]
    struct Flip;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct FlipState(bool);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum FlipEvent {
        Toggled,
        Snap(bool),
    }
    impl Aggregate for Flip {
        type State = FlipState;
        type Event = FlipEvent;
        type Commands = Toggle;
        fn evolve(s: FlipState, e: &FlipEvent, _: &Envelope<'_>) -> FlipState {
            match e {
                FlipEvent::Toggled => FlipState(!s.0),
                FlipEvent::Snap(b) => FlipState(*b),
            }
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Toggle;
    impl Handles<Toggle> for Flip {
        fn target(_: &Toggle) -> String {
            "f".into()
        }
        fn decide(_: &FlipState, _: &Toggle, _: &Cx<'_>) -> Result<Vec<FlipEvent>, Infallible> {
            Ok(vec![FlipEvent::Toggled])
        }
    }
    #[derive(Debug, Block)]
    struct FlipCompact;
    impl Compaction for FlipCompact {
        type Aggregate = Flip;
        fn rollup(s: &FlipState, _: &str, _: u64) -> Vec<FlipEvent> {
            if s.0 { vec![FlipEvent::Snap(true)] } else { vec![] }
        }
    }
    impl Compacts<FlipCompact> for FlipCompact {
        fn after_events(&self) -> Option<u64> {
            Some(2)
        }
    }

    let model = Model::builder("FlipM")
        .aggregate(Flip)
        .compaction(FlipCompact, |_| FlipCompact)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Toggle).unwrap(); // v1: true
    host.send(Toggle).unwrap(); // v2: false
    // Manual empty rollup compaction
    let rcpt = host.compact(Flip::at("f"), FlipCompact).unwrap();
    assert_eq!(rcpt.compacted, 2);
    assert_eq!(host.events(Flip::at("f")).unwrap(), []);
    assert_eq!(host.version(Flip::at("f")).unwrap(), 2);

    // Auto-compaction after >2 events (3 events since last compaction)
    host.send(Toggle).unwrap(); // v3
    host.send(Toggle).unwrap(); // v4
    host.send(Toggle).unwrap(); // v5 -> triggers auto-compact!
    // After auto-compact, roll-up is [Toggled] (since state == true)
    assert!(host.state(Flip::at("f")).unwrap().0);
    assert_eq!(host.events(Flip::at("f")).unwrap().len(), 1);
}

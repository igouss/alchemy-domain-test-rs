use alchemy_domain_test::effects::Due;
use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::LockMode;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Invariant, Message, Model, Story,
    Timestamp, Verify, act, rule,
};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::Duration;

// 8. check_rewrite_step disagrees with runtime rewrite_on when DELETES = true
//    (src/verify/step/blocks.rs:95-101 vs src/runtime/rewrite/mod.rs:195)
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: check_rewrite_step disagrees with runtime on DELETES invariant"]
fn bug_check_rewrite_step_disagrees_with_runtime_on_deletes_invariant() {
    #[derive(Debug, Block)]
    struct MustExist;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct ExistState {
        created: bool,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum ExistEvent {
        Created,
    }
    impl Aggregate for MustExist {
        type State = ExistState;
        type Event = ExistEvent;
        type Commands = Create;
        fn evolve(_: ExistState, _: &ExistEvent, _: &Envelope<'_>) -> ExistState {
            ExistState { created: true }
        }
        fn invariants() -> Vec<Invariant<ExistState>> {
            vec![Invariant::new("Created", rule!(|s| s.created))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Create;
    impl Handles<Create> for MustExist {
        fn target(_: &Create) -> String {
            "1".into()
        }
        fn decide(_: &ExistState, _: &Create, _: &Cx<'_>) -> Result<Vec<ExistEvent>, Infallible> {
            Ok(vec![ExistEvent::Created])
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct Erase;
    impl Rewrite for Erase {
        type Aggregate = MustExist;
        const DELETES: bool = true;
    }

    let model = Model::builder("EraseM").aggregate(MustExist).rewrite::<Erase>().build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Create).unwrap();
    let runtime_res = host.rewrite(MustExist::at("1"), Erase);
    let step_res = alchemy_domain_test::verify::check_rewrite_step::<Erase>(
        &Erase,
        "1",
        &[ExistEvent::Created],
        Timestamp::from_millis(0),
    );
    assert_eq!(
        runtime_res.is_ok(),
        step_res.is_ok(),
        "runtime rewrite_on ({runtime_res:?}) and check_rewrite_step ({step_res:?}) disagree on DELETES invariant checking"
    );
}

// ----------------------------------------------------------------------------
// 9. unschedule returns Ok(()) after a scheduled command already ran & rejected
//    (src/runtime/client/schedules.rs:154,245)
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: unschedule succeeds after rejected scheduled command"]
fn bug_unschedule_succeeds_after_rejected_scheduled_command() {
    #[derive(Debug, Block)]
    struct Gate;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum GateEvent {
        _Never,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    struct Closed;
    impl Aggregate for Gate {
        type State = ();
        type Event = GateEvent;
        type Commands = TryOpen;
        fn evolve((): (), _: &GateEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    #[command(rejection = Closed)]
    struct TryOpen;
    impl Handles<TryOpen> for Gate {
        fn target(_: &TryOpen) -> String {
            "g".into()
        }
        fn decide((): &(), _: &TryOpen, _: &Cx<'_>) -> Result<Vec<GateEvent>, Closed> {
            Err(Closed)
        }
    }

    let model = Model::builder("GateM").aggregate(Gate).build().unwrap();
    let host = Host::builder(model).start(Timestamp::from_millis(0)).build().unwrap();
    host.schedule(TryOpen, Due::after(Duration::from_secs(10)).id("sched-1")).unwrap();
    host.advance(Duration::from_secs(10));
    block_on(host.settle()).unwrap();
    // Command already fired and was rejected; unscheduling must report AlreadyExecuted!
    let res = host.unschedule(Gate::at("g"), "sched-1");
    assert!(
        res.is_err(),
        "unschedule returned Ok(()) for a scheduled command that already executed and was rejected"
    );
}

// ----------------------------------------------------------------------------
// 10. Compaction refuses a lossless delta rollup and contradicts check_compaction_step
//     (src/runtime/rewrite/compact.rs:125 vs src/rewrite/compaction.rs:34-37,96-114
//      and src/verify/step/blocks.rs:193-216)
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: compaction refuses lossless delta rollup"]
fn bug_compaction_refuses_lossless_delta_rollup_and_contradicts_check_compaction_step() {
    #[derive(Debug, Block)]
    struct Counter;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum CounterEvent {
        Added(i64),
    }
    impl Aggregate for Counter {
        type State = i64;
        type Event = CounterEvent;
        type Commands = Add;
        fn evolve(state: i64, event: &CounterEvent, _: &Envelope<'_>) -> i64 {
            let CounterEvent::Added(n) = event;
            state + n
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Add(i64);
    impl Handles<Add> for Counter {
        fn target(_: &Add) -> String {
            "1".into()
        }
        fn decide(_: &i64, cmd: &Add, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
            Ok(vec![CounterEvent::Added(cmd.0)])
        }
    }
    #[derive(Debug, Block)]
    struct RollupSum;
    impl Compaction for RollupSum {
        type Aggregate = Counter;
        fn rollup(state: &i64, _: &str, _: u64) -> Vec<CounterEvent> {
            vec![CounterEvent::Added(*state)]
        }
    }
    impl Compacts<RollupSum> for RollupSum {}

    // check_compaction_step verifies folding from initial (0): 0 + 10 == 10 (Ok).
    let step_res = alchemy_domain_test::verify::check_compaction_step::<RollupSum>(
        &10,
        "1",
        1,
        Timestamp::from_millis(0),
    );
    assert_eq!(step_res, Ok(vec![CounterEvent::Added(10)]));

    // Runtime compact() falsely rejects with "folding its roll-up from initial does not give
    // the state back" because compact.rs:125 also requires fold(state) == state (10 + 10 == 10).
    let model = Model::builder("CounterM")
        .aggregate(Counter)
        .compaction(RollupSum, |_| RollupSum)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(Add(10)).unwrap();
    let runtime_res = host.compact(Counter::at("1"), RollupSum);
    assert!(
        runtime_res.is_ok(),
        "host.compact rejected a lossless delta rollup that check_compaction_step accepted: {runtime_res:?}"
    );
}

// ----------------------------------------------------------------------------
// 11. Story::to_string() / Message::fmt_code emits invalid Rust syntax
//     (src/vault.rs:368-371, src/message/value.rs:157,311 vs docs/stories.md:
//      "Printed counterexamples from Verify, StepViolation, and Story::to_string()
//      are valid Rust story code that pastes directly into a #[test] #[story]")
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Story::to_string prints invalid Rust syntax"]
fn bug_story_to_string_prints_invalid_rust_for_message_types() {
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct WeirdPayload {
        map: BTreeMap<String, i64>,
        sealed: Sealed<String>,
        wait: Duration,
        inf: f64,
        nan: f64,
    }

    let mut map = BTreeMap::new();
    map.insert("k".to_string(), 1);
    let story = Story::new().when(WeirdPayload {
        map,
        sealed: Sealed::plain("c-1", "hi"),
        wait: Duration::from_secs(5),
        inf: f64::INFINITY,
        nan: f64::NAN,
    });
    let printed = story.to_string();

    assert!(
        !printed.contains("{\"k\": 1}"),
        "BTreeMap fmt_code emits invalid Rust syntax `{{\"k\": 1}}`: {printed}"
    );
    assert!(
        !printed.contains("Sealed { subject: \"c-1\", plain: \"hi\" }"),
        "Sealed fmt_code emits nonexistent private fields instead of Sealed::plain(..): {printed}"
    );
    assert!(
        !printed.contains("wait: 5s"),
        "Duration fmt_code emits invalid Rust literal `5s`: {printed}"
    );
    assert!(
        !printed.contains("inf: inf"),
        "f64::INFINITY fmt_code emits bare `inf` instead of `f64::INFINITY`: {printed}"
    );
    assert!(
        !printed.contains("nan: NaN"),
        "f64::NAN fmt_code emits bare `NaN` instead of `f64::NAN`: {printed}"
    );
}

// ----------------------------------------------------------------------------
// 12. Verify::lock strips whitespace inside string literals, allowing a rule
//     to be silently weakened into a tautology even in LockMode::Ci
//     (src/verify/lock/file.rs:24-35 vs docs/rules.md:38-39 and
//      src/verify/builder.rs:383-384)
// ----------------------------------------------------------------------------

#[test]
#[ignore = "known bug reproducer: Verify::lock strips whitespace inside string literals"]
fn bug_verify_lock_allows_weakening_whitespace_in_string_literal_to_tautology() {
    #[derive(Debug, Block)]
    struct TagAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    struct TagEvent(String);
    impl Aggregate for TagAgg {
        type State = String;
        type Event = TagEvent;
        type Commands = SetTag;
        fn evolve(_: String, e: &TagEvent, _: &Envelope<'_>) -> String {
            e.0.clone()
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct SetTag(String);
    impl Handles<SetTag> for TagAgg {
        fn target(_: &SetTag) -> String {
            "1".into()
        }
        fn decide(_: &String, c: &SetTag, _: &Cx<'_>) -> Result<Vec<TagEvent>, Infallible> {
            Ok(vec![TagEvent(c.0.clone())])
        }
    }

    let lock_path = std::path::PathBuf::from(format!(
        "/tmp/alchemy_breaker_lock_bug_{}.lock",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&lock_path);

    let m1 = Model::builder("LockBug")
        .aggregate(TagAgg)
        .invariant("HasSpace", rule!(|w| w.events(TagAgg).all(|(_, e)| e.0.contains(' '))))
        .build()
        .unwrap();
    Verify::new(&InMemory::new(m1))
        .commands([act(SetTag("a b".into()))])
        .walks(0, 0)
        .depth(1)
        .lock_with(&lock_path, LockMode::Check)
        .run()
        .unwrap();

    let m2 = Model::builder("LockBug")
        .aggregate(TagAgg)
        .invariant("HasSpace", rule!(|w| w.events(TagAgg).all(|(_, e)| e.0.contains(""))))
        .build()
        .unwrap();
    let res = Verify::new(&InMemory::new(m2))
        .commands([act(SetTag("a b".into()))])
        .walks(0, 0)
        .depth(1)
        .lock_with(&lock_path, LockMode::Ci)
        .run();

    let _ = std::fs::remove_file(&lock_path);
    assert!(
        res.is_err(),
        "Verify::lock in CI mode silently accepted weakening `s.contains(\" \")` into `s.contains(\"\")`: {res:?}"
    );
}

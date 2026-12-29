use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::projection::{Batches, Projection, Projects};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Exit, Fold, Folds, Handles, InMemory, Message,
    Model, Redacted, Story, View,
};
use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;
use std::time::Duration;

// ============================================================================
// 2. Sealed Values & Vault Irreversibility
// ============================================================================

#[derive(Debug, Block)]
struct VaultAgg;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct VaultState {
    seen: Vec<Sealed<String>>,
    plain_at_decide: bool,
}

#[derive(Clone, Debug, PartialEq, Message)]
struct StoredContainersPayload {
    v: Vec<Sealed<String>>,
    vd: VecDeque<Sealed<String>>,
    opt: Option<Sealed<String>>,
    bx: Box<Sealed<String>>,
    ok: Result<Sealed<String>, Sealed<String>>,
    err: Result<Sealed<String>, Sealed<String>>,
    tup: (Sealed<String>, Sealed<String>),
    rs: Redacted<Sealed<String>>,
    sr: Sealed<Redacted<String>>,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum VaultEvent {
    StoredContainers(Box<StoredContainersPayload>),
    StoredOne { s: Sealed<String> },
    SawPlainAtDecide,
}

impl Aggregate for VaultAgg {
    type State = VaultState;
    type Event = VaultEvent;
    type Commands = (StoreContainers, StoreOne, StoreFreshPlain, StoreSet);
    fn evolve(mut state: VaultState, event: &VaultEvent, _: &Envelope<'_>) -> VaultState {
        match event {
            VaultEvent::StoredContainers(payload) => {
                if let Some(s) = &payload.opt {
                    state.seen.push(s.clone());
                }
            }
            VaultEvent::StoredOne { s } => state.seen.push(s.clone()),
            VaultEvent::SawPlainAtDecide => state.plain_at_decide = true,
        }
        state
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StoreContainers {
    id: String,
    v: Vec<Sealed<String>>,
    vd: VecDeque<Sealed<String>>,
    opt: Option<Sealed<String>>,
    bx: Box<Sealed<String>>,
    ok: Result<Sealed<String>, Sealed<String>>,
    err: Result<Sealed<String>, Sealed<String>>,
    tup: (Sealed<String>, Sealed<String>),
    rs: Redacted<Sealed<String>>,
    sr: Sealed<Redacted<String>>,
}

impl Handles<StoreContainers> for VaultAgg {
    fn target(c: &StoreContainers) -> String {
        c.id.clone()
    }
    fn decide(
        _: &VaultState,
        c: &StoreContainers,
        _: &Cx<'_>,
    ) -> Result<Vec<VaultEvent>, Infallible> {
        let any_plain = c.v.iter().any(Sealed::is_plain)
            || c.vd.iter().any(Sealed::is_plain)
            || c.opt.as_ref().is_some_and(Sealed::is_plain)
            || c.bx.is_plain()
            || c.ok.as_ref().is_ok_and(Sealed::is_plain)
            || c.err.as_ref().is_err_and(Sealed::is_plain)
            || c.tup.0.is_plain()
            || c.tup.1.is_plain()
            || c.rs.value().is_plain()
            || c.sr.is_plain();
        let mut events = vec![];
        if any_plain {
            events.push(VaultEvent::SawPlainAtDecide);
        }
        events.push(VaultEvent::StoredContainers(Box::new(StoredContainersPayload {
            v: c.v.clone(),
            vd: c.vd.clone(),
            opt: c.opt.clone(),
            bx: c.bx.clone(),
            ok: c.ok.clone(),
            err: c.err.clone(),
            tup: c.tup.clone(),
            rs: c.rs.clone(),
            sr: c.sr.clone(),
        })));
        Ok(events)
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StoreOne {
    id: String,
    s: Sealed<String>,
}

impl Handles<StoreOne> for VaultAgg {
    fn target(c: &StoreOne) -> String {
        c.id.clone()
    }
    fn decide(_: &VaultState, c: &StoreOne, _: &Cx<'_>) -> Result<Vec<VaultEvent>, Infallible> {
        let mut out = vec![];
        if c.s.is_plain() {
            out.push(VaultEvent::SawPlainAtDecide);
        }
        out.push(VaultEvent::StoredOne { s: c.s.clone() });
        Ok(out)
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StoreFreshPlain {
    id: String,
    subject: String,
    val: String,
}

impl Handles<StoreFreshPlain> for VaultAgg {
    fn target(c: &StoreFreshPlain) -> String {
        c.id.clone()
    }
    fn decide(
        _: &VaultState,
        c: &StoreFreshPlain,
        _: &Cx<'_>,
    ) -> Result<Vec<VaultEvent>, Infallible> {
        Ok(vec![VaultEvent::StoredOne { s: Sealed::plain(c.subject.clone(), c.val.clone()) }])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StoreSet {
    id: String,
    set: BTreeSet<String>,
}

impl Handles<StoreSet> for VaultAgg {
    fn target(c: &StoreSet) -> String {
        c.id.clone()
    }
    fn decide(_: &VaultState, _: &StoreSet, _: &Cx<'_>) -> Result<Vec<VaultEvent>, Infallible> {
        Ok(vec![])
    }
}

#[derive(Query)]
#[query(input = String, output = Option<String>)]
struct OpenLatest;

impl Answers<OpenLatest> for OpenLatest {
    fn answer(&self, id: &String, ask: &Ask<'_>) -> Exit<Option<String>, Infallible> {
        let st = ask.world().state(VaultAgg::at(id.clone()));
        let last = st.seen.last().and_then(|s| ask.open(s));
        Exit::Success(last)
    }
}

#[test]
fn vault_auto_seals_all_nested_containers_on_arrival_and_schedule() {
    let model = Model::builder("VaultM")
        .aggregate(VaultAgg)
        .query(OpenLatest, |_| OpenLatest)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    let p = |s: &str| Sealed::plain("alice", s);
    host.send(StoreContainers {
        id: "1".into(),
        v: vec![p("v")],
        vd: VecDeque::from([p("vd")]),
        opt: Some(p("opt")),
        bx: Box::new(p("bx")),
        ok: Ok(p("ok")),
        err: Err(p("err")),
        tup: (p("t0"), p("t1")),
        rs: Redacted::new(p("rs")),
        sr: Sealed::plain("alice", Redacted::new("sr".into())),
    })
    .expect("auto-sealed containers must commit");

    let st = host.state(VaultAgg::at("1")).unwrap();
    assert!(!st.plain_at_decide, "decide must never see plain Sealed<T>");
    assert_eq!(host.query(OpenLatest, "1".into()).unwrap(), Some("opt".into()));

    // Check scheduled command sealing
    host.schedule(
        StoreOne { id: "1".into(), s: Sealed::plain("alice", "sched") },
        Due::after(Duration::from_secs(10)),
    )
    .unwrap();
    host.advance(Duration::from_secs(10));
    block_on(host.settle()).unwrap();
    let st = host.state(VaultAgg::at("1")).unwrap();
    assert!(!st.plain_at_decide, "scheduled command must be sealed before decide");
    assert_eq!(host.query(OpenLatest, "1".into()).unwrap(), Some("sched".into()));
}

#[test]
fn vault_shred_is_irreversible_even_after_new_command_or_shred_for_reuse() {
    let model = Model::builder("VaultM")
        .aggregate(VaultAgg)
        .query(OpenLatest, |_| OpenLatest)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "v1") }).unwrap();
    assert_eq!(host.query(OpenLatest, "1".into()).unwrap(), Some("v1".into()));

    // Permanent shred
    host.shred("alice").unwrap();
    assert_eq!(host.query(OpenLatest, "1".into()).unwrap(), None);

    // Sending a new command for permanently shredded subject must fail with SubjectShredded defect
    let err = host
        .send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "v2") })
        .expect_err("permanently shredded subject cannot be sealed for again");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(host.state(VaultAgg::at("1")).unwrap().seen.len(), 1);

    // Per rustdoc on Vault::shred_for_reuse: explicitly allows sealing under a new generation
    // while keeping prior copies unreadable.
    host.shred_for_reuse("alice").unwrap();
    host.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "v3") }).unwrap();
    let st = host.state(VaultAgg::at("1")).unwrap();
    assert!(!st.plain_at_decide);
    assert_eq!(host.query(OpenLatest, "1".into()).unwrap(), Some("v3".into()));
}

#[test]
fn vault_unsealed_guard_blocks_all_producers() {
    check_unsealed_aggregate_and_decision();
    check_unsealed_story_rewrite_compact_view();
    check_unsealed_projections();
}

fn check_unsealed_aggregate_and_decision() {
    // (b) Decision::decide slot 2 after slot 1 recorded a valid event -> rollback slot 1!
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct DecisionLeak {
        a: String,
        b: String,
    }
    #[derive(Debug, Block)]
    struct LeakDec;
    impl Decision for LeakDec {
        type Command = DecisionLeak;
        type Reads = (Slot<VaultAgg>, Slot<VaultAgg>);
        fn reads(c: &DecisionLeak) -> (String, String) {
            (c.a.clone(), c.b.clone())
        }
        fn decide(
            (s1, s2): &mut Self::Reads,
            _: &DecisionLeak,
            _: &Cx<'_>,
        ) -> Result<(), Infallible> {
            s1.record(VaultEvent::SawPlainAtDecide);
            s2.record(VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") });
            Ok(())
        }
    }

    // (a) Aggregate::decide
    let model = Model::builder("VaultM").aggregate(VaultAgg).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    let err = host
        .send(StoreFreshPlain { id: "1".into(), subject: "alice".into(), val: "leak".into() })
        .expect_err("plain Sealed in event must die");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(host.version(VaultAgg::at("1")).unwrap(), 0);
    assert_eq!(host.events(VaultAgg::at("1")).unwrap(), []);

    let m = Model::builder("DecLeak").aggregate(VaultAgg).decision(LeakDec).build().unwrap();
    let h = Host::builder(m).build().unwrap();
    let err = h
        .send(DecisionLeak { a: "a".into(), b: "b".into() })
        .expect_err("decision emitting plain Sealed on slot 2 must die");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(h.version(VaultAgg::at("a")).unwrap(), 0, "slot 1 must roll back");
    assert_eq!(h.version(VaultAgg::at("b")).unwrap(), 0);
}

fn check_unsealed_story_rewrite_compact_view() {
    // (d) Rewrite::event
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct LeakRewrite;
    impl Rewrite for LeakRewrite {
        type Aggregate = VaultAgg;
        fn event(&self, _: &VaultEvent, _: &Envelope<'_>) -> Option<VaultEvent> {
            Some(VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") })
        }
    }
    // (e) Compaction::rollup
    #[derive(Debug, Block)]
    struct LeakCompact;
    impl Compaction for LeakCompact {
        type Aggregate = VaultAgg;
        fn rollup(_: &VaultState, _: &str, _: u64) -> Vec<VaultEvent> {
            vec![VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") }]
        }
    }
    impl Compacts<LeakCompact> for LeakCompact {}
    // (f) View emit
    #[derive(Debug, View)]
    #[view(sources(VaultAgg), event = VaultEvent)]
    struct LeakView;
    impl Folds<VaultAgg> for LeakView {
        fn fold((): (), _: &Fold<'_, VaultAgg>) {}
        fn emit(_: &Fold<'_, VaultAgg>, (): &(), (): &()) -> Vec<VaultEvent> {
            vec![VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") }]
        }
    }

    // (c) Story::given
    let m = Model::builder("GivenLeak").aggregate(VaultAgg).build().unwrap();
    let f = Story::new()
        .given(VaultAgg::at("1"), [VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") }])
        .outcome_on(&InMemory::new(m))
        .expect_err("given with plain Sealed must fail");
    assert!(!f.reason().is_empty());

    let m = Model::builder("RewLeak").aggregate(VaultAgg).rewrite::<LeakRewrite>().build().unwrap();
    let h = Host::builder(m).build().unwrap();
    h.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "ok") }).unwrap();
    let err =
        h.rewrite(VaultAgg::at("1"), LeakRewrite).expect_err("rewrite emitting plain must die");
    assert!(matches!(err, HostError::Defect(_)));
    let evs = h.events(VaultAgg::at("1")).unwrap();
    assert_eq!(evs.len(), 1);
    if let VaultEvent::StoredOne { s } = &evs[0].event {
        assert!(!s.is_plain(), "rewrite stored a plain Sealed");
    }

    let m = Model::builder("CmpLeak")
        .aggregate(VaultAgg)
        .compaction(LeakCompact, |_| LeakCompact)
        .build()
        .unwrap();
    let h = Host::builder(m).build().unwrap();
    h.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "ok") }).unwrap();
    let err =
        h.compact(VaultAgg::at("1"), LeakCompact).expect_err("compaction emitting plain must die");
    assert!(matches!(err, HostError::Defect(_)));

    let m = Model::builder("ViewLeak").aggregate(VaultAgg).view(LeakView).build().unwrap();
    let h = Host::builder(m).build().unwrap();
    h.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "ok") }).unwrap();
    assert!(!h.failures().is_empty(), "view emitting plain must record failure");
}

fn check_unsealed_projections() {
    // (g) Projection append & replace (unbatched and batched)
    #[derive(Debug, Stream)]
    #[stream(event = VaultEvent)]
    struct LeakStream;
    #[derive(Debug, Projection)]
    #[projection(sources(VaultAgg), writes(LeakStream))]
    struct LeakAppendProj;
    impl Projects<VaultAgg> for LeakAppendProj {
        fn project(
            &mut self,
            _: &Fold<'_, VaultAgg>,
            out: &mut StreamWrites,
        ) -> Result<(), Defect> {
            out.append(LeakStream, VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") });
            Ok(())
        }
    }
    #[derive(Debug, Projection)]
    #[projection(sources(VaultAgg), writes(LeakStream), batches)]
    struct LeakBatchReplaceProj;
    impl Projects<VaultAgg> for LeakBatchReplaceProj {
        fn project(
            &mut self,
            _: &Fold<'_, VaultAgg>,
            out: &mut StreamWrites,
        ) -> Result<(), Defect> {
            out.replace(LeakStream, [VaultEvent::StoredOne { s: Sealed::plain("alice", "leak") }]);
            Ok(())
        }
    }
    impl Batches for LeakBatchReplaceProj {
        fn flush(&mut self) -> Result<(), Defect> {
            Ok(())
        }
    }

    let m = Model::builder("ProjLeak")
        .aggregate(VaultAgg)
        .stream(LeakStream)
        .projection(|_| LeakAppendProj)
        .build()
        .unwrap();
    let h = Host::builder(m).build().unwrap();
    h.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "ok") }).unwrap();
    assert!(!h.failures().is_empty(), "projection appending plain Sealed must record failure");
    assert_eq!(h.entries(LeakStream, "1").unwrap(), []);

    let m = Model::builder("ProjBatchLeak")
        .aggregate(VaultAgg)
        .stream(LeakStream)
        .projection_in_batches(2, |_| LeakBatchReplaceProj)
        .build()
        .unwrap();
    let h = Host::builder(m).build().unwrap();
    h.send(StoreOne { id: "1".into(), s: Sealed::plain("alice", "ok") }).unwrap();
    assert!(
        !h.failures().is_empty(),
        "batched projection replacing with plain Sealed must record failure"
    );
    assert_eq!(h.entries(LeakStream, "1").unwrap(), []);
}

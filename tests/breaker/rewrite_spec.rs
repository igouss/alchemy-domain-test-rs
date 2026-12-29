use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::host::{Host, HostError};
use alchemy_domain_test::projection::{Batches, Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::rewrite::{Batch, Compaction, Compacts, Rewrite};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Envelope, Fold, Folds, Handles, Invariant, Message,
    Model, View, rule,
};
use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::rc::Rc;

// ============================================================================
// 4. Rewrites, Compactions, Layered Views, Batches, & Streams
// ============================================================================

#[derive(Debug, Block)]
struct LogAgg;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct LogState {
    sum: i64,
    items: Vec<(String, i64)>,
}

#[derive(Clone, Debug, PartialEq, Message)]
enum LogEvent {
    Added { key: String, val: i64 },
}

impl Aggregate for LogAgg {
    type State = LogState;
    type Event = LogEvent;
    type Commands = AddLog;
    fn evolve(mut s: LogState, e: &LogEvent, _: &Envelope<'_>) -> LogState {
        let LogEvent::Added { key, val } = e;
        s.sum += val;
        s.items.push((key.clone(), *val));
        s
    }
    fn invariants() -> Vec<Invariant<LogState>> {
        vec![Invariant::new("NonNegSum", rule!(|s| s.sum >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct AddLog {
    id: String,
    entries: Vec<(String, i64)>,
}

impl Handles<AddLog> for LogAgg {
    fn target(c: &AddLog) -> String {
        c.id.clone()
    }
    fn decide(_: &LogState, c: &AddLog, _: &Cx<'_>) -> Result<Vec<LogEvent>, Infallible> {
        Ok(c.entries.iter().map(|(k, v)| LogEvent::Added { key: k.clone(), val: *v }).collect())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DropAll;

impl Rewrite for DropAll {
    type Aggregate = LogAgg;
    const DELETES: bool = true;
    fn event(&self, _: &LogEvent, _: &Envelope<'_>) -> Option<LogEvent> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DropTrailing;

impl Rewrite for DropTrailing {
    type Aggregate = LogAgg;
    fn event(&self, e: &LogEvent, _: &Envelope<'_>) -> Option<LogEvent> {
        let LogEvent::Added { key, .. } = e;
        if key == "drop" { None } else { Some(e.clone()) }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct BreakSum;

impl Rewrite for BreakSum {
    type Aggregate = LogAgg;
    fn event(&self, e: &LogEvent, _: &Envelope<'_>) -> Option<LogEvent> {
        let LogEvent::Added { key, .. } = e;
        Some(LogEvent::Added { key: key.clone(), val: -10 })
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct RenameKey {
    from: String,
    to: String,
}

impl Rewrite for RenameKey {
    type Aggregate = LogAgg;
    fn event(&self, e: &LogEvent, _: &Envelope<'_>) -> Option<LogEvent> {
        let LogEvent::Added { key, val } = e;
        if key == &self.from {
            Some(LogEvent::Added { key: self.to.clone(), val: *val })
        } else {
            Some(e.clone())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
enum V1Event {
    SawKey { key: String, val: i64 },
}

#[derive(Debug, View)]
#[view(sources(LogAgg), state = i64, event = V1Event)]
struct V1;

impl Folds<LogAgg> for V1 {
    fn keys(_: &Ref<LogAgg>, e: &LogEvent, (): &()) -> Vec<To> {
        let LogEvent::Added { key, .. } = e;
        vec![To::key(key.clone())]
    }
    fn fold(s: i64, f: &Fold<'_, LogAgg>) -> i64 {
        let LogEvent::Added { val, .. } = f.event;
        s + val
    }
    fn emit(f: &Fold<'_, LogAgg>, _: &i64, _: &i64) -> Vec<V1Event> {
        let LogEvent::Added { key, val } = f.event;
        vec![V1Event::SawKey { key: key.clone(), val: *val }]
    }
}

#[derive(Debug, View)]
#[view(sources(Emitted<V1>), state = i64)]
struct V2;

impl Folds<Emitted<V1>> for V2 {
    fn keys(_: &Ref<Emitted<V1>>, e: &V1Event, _: &i64) -> Vec<To> {
        let V1Event::SawKey { key, .. } = e;
        vec![To::key(key.clone())]
    }
    fn fold(s: i64, f: &Fold<'_, Emitted<V1>>) -> i64 {
        let V1Event::SawKey { val, .. } = f.event;
        s + val
    }
}

#[test]
fn rewrite_delete_trailing_and_all_preserves_seq_and_version() {
    let model = Model::builder("SeqM")
        .aggregate(LogAgg)
        .rewrite::<DropTrailing>()
        .rewrite::<DropAll>()
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(AddLog { id: "1".into(), entries: vec![("keep".into(), 1), ("drop".into(), 2)] })
        .unwrap();
    assert_eq!(host.version(LogAgg::at("1")).unwrap(), 2);

    // Delete trailing event (seq is 0-indexed: first event has seq 0)
    let initial_seq = host.events(LogAgg::at("1")).unwrap()[0].seq;
    host.rewrite(LogAgg::at("1"), DropTrailing).unwrap();
    assert_eq!(host.version(LogAgg::at("1")).unwrap(), 2, "version must not drop after rewrite");
    let evs = host.events(LogAgg::at("1")).unwrap();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].seq, initial_seq);

    // Subsequent commit must get next seq (never reuse deleted seq)
    host.send(AddLog { id: "1".into(), entries: vec![("after".into(), 5)] }).unwrap();
    let evs = host.events(LogAgg::at("1")).unwrap();
    assert_eq!(evs.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![initial_seq, initial_seq + 2]);
    assert_eq!(host.version(LogAgg::at("1")).unwrap(), 3);

    // Delete ALL events
    host.rewrite(LogAgg::at("1"), DropAll).unwrap();
    assert_eq!(host.version(LogAgg::at("1")).unwrap(), 3, "version must remain 3 after DropAll");
    assert_eq!(host.events(LogAgg::at("1")).unwrap(), []);

    // Subsequent commit must get next seq (never reset to initial_seq)
    host.send(AddLog { id: "1".into(), entries: vec![("fresh".into(), 7)] }).unwrap();
    let evs = host.events(LogAgg::at("1")).unwrap();
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].seq, initial_seq + 3, "deleted seq must never be reused");
    assert_eq!(host.version(LogAgg::at("1")).unwrap(), 4);
}

#[test]
fn rewrite_layered_views_key_change_no_stale_keys_and_invariant_rollback() {
    let model = Model::builder("LayM")
        .aggregate(LogAgg)
        .view(V1)
        .view(V2)
        .rewrite::<RenameKey>()
        .rewrite::<BreakSum>()
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(AddLog { id: "1".into(), entries: vec![("old".into(), 10)] }).unwrap();
    assert_eq!(host.view(V1, "old").unwrap(), Some(10));
    assert_eq!(host.view(V2, "old").unwrap(), Some(10));

    // Rename key from "old" to "new" -> "old" must no longer exist (or be cleared) in V1 and V2
    host.rewrite(LogAgg::at("1"), RenameKey { from: "old".into(), to: "new".into() }).unwrap();
    assert_eq!(host.view(V1, "new").unwrap(), Some(10));
    assert_eq!(host.view(V2, "new").unwrap(), Some(10));
    assert_eq!(host.view(V1, "old").unwrap(), None, "stale key lingered in V1 after rewrite");
    assert_eq!(host.view(V2, "old").unwrap(), None, "stale key lingered in V2 after rewrite");

    // Refused rewrite must leave everything unchanged
    let err = host
        .rewrite(LogAgg::at("1"), BreakSum)
        .expect_err("rewrite breaking NonNegSum must be refused");
    assert!(matches!(err, HostError::InvariantBroken(_)));
    assert_eq!(host.state(LogAgg::at("1")).unwrap().sum, 10);
    assert_eq!(host.view(V1, "new").unwrap(), Some(10));
    assert_eq!(host.view(V2, "new").unwrap(), Some(10));
}

#[test]
fn compaction_multi_event_and_archive_defect_rollback() {
    #[derive(Debug, Block)]
    struct SumAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct SumState {
        sum: i64,
    }
    #[derive(Clone, Debug, PartialEq, Message)]
    enum SumEvent {
        Add(i64),
        Set(i64),
    }
    impl Aggregate for SumAgg {
        type State = SumState;
        type Event = SumEvent;
        type Commands = DoAdd;
        fn evolve(s: SumState, e: &SumEvent, _: &Envelope<'_>) -> SumState {
            match e {
                SumEvent::Add(n) => SumState { sum: s.sum + n },
                SumEvent::Set(n) => SumState { sum: *n },
            }
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct DoAdd(i64);
    impl Handles<DoAdd> for SumAgg {
        fn target(_: &DoAdd) -> String {
            "1".into()
        }
        fn decide(_: &SumState, c: &DoAdd, _: &Cx<'_>) -> Result<Vec<SumEvent>, Infallible> {
            Ok(vec![SumEvent::Add(c.0)])
        }
    }
    #[derive(Debug, Block)]
    struct ExpandCompact;
    impl Compaction for ExpandCompact {
        type Aggregate = SumAgg;
        fn rollup(s: &SumState, _: &str, _: u64) -> Vec<SumEvent> {
            vec![SumEvent::Set(s.sum), SumEvent::Add(0), SumEvent::Add(0)]
        }
    }
    impl Compacts<ExpandCompact> for ExpandCompact {}

    #[derive(Debug, Block)]
    struct FailingArchiveCompact;
    impl Compaction for FailingArchiveCompact {
        type Aggregate = SumAgg;
        fn rollup(s: &SumState, _: &str, _: u64) -> Vec<SumEvent> {
            vec![SumEvent::Set(s.sum)]
        }
    }
    struct FailArch;
    impl Compacts<FailingArchiveCompact> for FailArch {
        fn archive(&self, _: &Batch<'_, SumAgg>) -> Result<(), Defect> {
            Err(Defect::new("archive boom"))
        }
    }

    let model = Model::builder("CmpM")
        .aggregate(SumAgg)
        .compaction(ExpandCompact, |_| ExpandCompact)
        .compaction(FailingArchiveCompact, |_| FailArch)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(DoAdd(10)).unwrap();
    assert_eq!(host.version(SumAgg::at("1")).unwrap(), 1);

    // Failing archive must roll back completely
    let err = host
        .compact(SumAgg::at("1"), FailingArchiveCompact)
        .expect_err("failing archive must fail compaction");
    assert!(matches!(err, HostError::Defect(_)));
    assert_eq!(host.events(SumAgg::at("1")).unwrap().len(), 1);
    assert_eq!(host.version(SumAgg::at("1")).unwrap(), 1);

    // Compaction expanding 1 event into 3 events
    let _ = host.compact(SumAgg::at("1"), ExpandCompact);
    // Next command must commit with strictly increasing seqs
    host.send(DoAdd(5)).unwrap();
    let evs = host.events(SumAgg::at("1")).unwrap();
    let seqs: Vec<u64> = evs.iter().map(|e| e.seq).collect();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "event seqs must remain strictly increasing after expanding compaction: {seqs:?}"
    );
    assert_eq!(host.state(SumAgg::at("1")).unwrap().sum, 15);
}

#[test]
fn batched_projection_flush_failure_rollback_and_replace_order() {
    #[derive(Debug, Stream)]
    #[stream(event = LogEvent)]
    struct LogStream;

    #[derive(Debug, Projection)]
    #[projection(sources(LogAgg), rewrites(LogAgg), writes(LogStream), batches)]
    struct BatchProj {
        fail_flush: bool,
        batch: Vec<i64>,
        _built: Rc<Cell<usize>>,
        flushed: Rc<RefCell<Vec<Vec<i64>>>>,
    }
    impl Projects<LogAgg> for BatchProj {
        fn project(&mut self, f: &Fold<'_, LogAgg>, out: &mut StreamWrites) -> Result<(), Defect> {
            let LogEvent::Added { val, .. } = f.event;
            if *val == -99 {
                self.fail_flush = true;
            }
            self.batch.push(*val);
            if *val == 77 {
                out.replace(
                    LogStream,
                    [
                        LogEvent::Added { key: "r1".into(), val: 1 },
                        LogEvent::Added { key: "r2".into(), val: 2 },
                    ],
                );
            } else {
                out.append(LogStream, f.event.clone());
            }
            Ok(())
        }
    }
    impl Rewrites<LogAgg> for BatchProj {
        fn rewrite(
            &mut self,
            _: &Rewritten<'_, LogAgg>,
            _: &mut StreamWrites,
        ) -> Result<(), Defect> {
            Ok(())
        }
    }
    impl Batches for BatchProj {
        fn flush(&mut self) -> Result<(), Defect> {
            let b = std::mem::take(&mut self.batch);
            if self.fail_flush {
                self.fail_flush = false;
                return Err(Defect::new("flush failed"));
            }
            self.flushed.borrow_mut().push(b);
            Ok(())
        }
    }

    let built = Rc::new(Cell::new(0));
    let flushed = Rc::new(RefCell::new(Vec::new()));
    let b2 = built.clone();
    let f2 = flushed.clone();
    let model = Model::builder("BatchM")
        .aggregate(LogAgg)
        .stream(LogStream)
        .projection_in_batches(3, move |_| {
            b2.set(b2.get() + 1);
            BatchProj { fail_flush: false, batch: vec![], _built: b2.clone(), flushed: f2.clone() }
        })
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    // Normal commit
    host.send(AddLog { id: "1".into(), entries: vec![("a".into(), 1)] }).unwrap();
    assert_eq!(host.entries(LogStream, "1").unwrap().len(), 1);
    let built_before = built.get();

    // Failing flush discards stream writes and rebuilds projection
    host.send(AddLog { id: "1".into(), entries: vec![("b".into(), 2), ("c".into(), -99)] })
        .unwrap();
    assert_ne!(host.failures(), []);
    assert_eq!(
        host.entries(LogStream, "1").unwrap().len(),
        1,
        "failed batch must discard stream writes"
    );
    assert!(built.get() > built_before, "projection must be rebuilt after failing flush");

    // StreamWrites::replace(1 -> 2)
    host.send(AddLog {
        id: "2".into(),
        entries: vec![("x".into(), 10), ("y".into(), 77), ("z".into(), 20)],
    })
    .unwrap();
    let entries = host.entries(LogStream, "2").unwrap();
    let vals: Vec<i64> = entries
        .iter()
        .map(|e| {
            let LogEvent::Added { val, .. } = e.event;
            val
        })
        .collect();
    assert_eq!(vals, vec![10, 1, 2, 20], "replace(1 -> 2) must preserve surrounding order");
    let seqs: Vec<u64> = entries.iter().map(|e| e.seq).collect();
    assert!(
        seqs.windows(2).all(|w| w[0] < w[1]),
        "stream entry seqs must be strictly increasing: {seqs:?}"
    );
}

//! A projection handed its inputs in batches (upstream's `batch` option): what one step gives a
//! key is one batch, split by the projection's size and into runs of one kind, each run
//! flushed. A story hands every batch over as its step ends, a host as what set it off ends,
//! and a read of the model, a rewrite and a compaction take what is held first.

use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::host::Host;
use alchemy_domain_test::model::{DefinitionProblem, ModelBuilder};
use alchemy_domain_test::projection::{Batches, Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::telemetry::{AttributeValue, DomainAttribute, Histogram, Recorder};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Handles, InMemory, Int,
    Message, Model, Policy, Reacts, Story, Trigger, story,
};
use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;

/// Numbers added up under an id.
#[derive(Debug, Block)]
struct Tally;
#[derive(Clone, Debug, PartialEq, Message)]
enum TallyEvent {
    Added { n: Int },
}
impl Aggregate for Tally {
    type State = ();
    type Event = TallyEvent;
    type Commands = Add;
    fn evolve((): (), _: &TallyEvent, _: &Envelope<'_>) {}
}

/// Adds each number, an event each.
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Add {
    id: &'static str,
    ns: Vec<Int>,
}
impl Handles<Add> for Tally {
    fn target(add: &Add) -> String {
        add.id.to_string()
    }
    fn decide((): &(), add: &Add, _: &Cx<'_>) -> Result<Vec<TallyEvent>, Infallible> {
        Ok(add.ns.iter().map(|n| TallyEvent::Added { n: *n }).collect())
    }
}

/// A memo about a tally.
#[derive(Debug, Block)]
struct Memo;
#[derive(Clone, Debug, PartialEq, Message)]
enum MemoEvent {
    Noted { tally: &'static str },
}
impl Aggregate for Memo {
    type State = ();
    type Event = MemoEvent;
    type Commands = Jot;
    fn evolve((): (), _: &MemoEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Jot {
    tally: &'static str,
}
impl Handles<Jot> for Memo {
    fn target(_: &Jot) -> String {
        "m-1".to_string()
    }
    fn decide((): &(), jot: &Jot, _: &Cx<'_>) -> Result<Vec<MemoEvent>, Infallible> {
        Ok(vec![MemoEvent::Noted { tally: jot.tally }])
    }
}

/// Adds one to every number a tally recorded.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct Bump;
impl Rewrite for Bump {
    type Aggregate = Tally;
    fn event(&self, event: &TallyEvent, _: &Envelope<'_>) -> Option<TallyEvent> {
        let TallyEvent::Added { n } = event;
        Some(TallyEvent::Added { n: Int::new(n.get() + 1) })
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Total {
    n: Int,
}
#[derive(Debug, Stream)]
#[stream(event = Total)]
struct Totals;

/// One input as the projection was handed it.
#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Added(i64),
    Noted,
    Rewritten(Option<i64>, Option<i64>),
}

/// Each run the projection wrote, in order.
type Runs = RefCell<Vec<Vec<Seen>>>;

/// Gathers what it is handed, and writes each run at once; a run that holds a -1 it does not
/// write. A tally's 0 is no input of it; every number is also a total of the tally's stream.
#[derive(Debug, Projection)]
#[projection(sources(Tally, Memo), rewrites(Tally), writes(Totals), batches)]
struct Tallies {
    run: RefCell<Vec<Seen>>,
    runs: Rc<Runs>,
}

impl Projects<Tally> for Tallies {
    fn keys(source: &Ref<Tally>, event: &TallyEvent, (): &()) -> Vec<To> {
        let TallyEvent::Added { n } = event;
        if *n == 0 { Vec::new() } else { vec![To::key(source.id())] }
    }
    fn project(&self, input: &Fold<'_, Tally>, writes: &mut StreamWrites) -> Result<(), Defect> {
        let TallyEvent::Added { n } = input.event;
        self.run.borrow_mut().push(Seen::Added(n.get()));
        writes.append(Totals, Total { n: *n });
        Ok(())
    }
}

impl Projects<Memo> for Tallies {
    fn keys(_: &Ref<Memo>, event: &MemoEvent, (): &()) -> Vec<To> {
        let MemoEvent::Noted { tally } = event;
        vec![To::key(*tally)]
    }
    fn project(&self, _: &Fold<'_, Memo>, _: &mut StreamWrites) -> Result<(), Defect> {
        self.run.borrow_mut().push(Seen::Noted);
        Ok(())
    }
}

impl Rewrites<Tally> for Tallies {
    fn rewrite(
        &self,
        input: &Rewritten<'_, Tally>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let n = |event: Option<&TallyEvent>| event.map(|TallyEvent::Added { n }| n.get());
        self.run.borrow_mut().push(Seen::Rewritten(n(input.before), n(input.after)));
        writes.replace(Totals, input.after.map(|TallyEvent::Added { n }| Total { n: *n }));
        Ok(())
    }
}

impl Batches for Tallies {
    fn flush(&self) -> Result<(), Defect> {
        if self.run.borrow().contains(&Seen::Added(-1)) {
            return Err(Defect::new("a run with a -1 is not written"));
        }
        self.runs.borrow_mut().push(self.run.take());
        Ok(())
    }
}

/// The model, its projection handed `size` inputs at most at once.
fn tallies(size: usize) -> ModelBuilder {
    Model::builder("Tallies")
        .aggregate(Tally)
        .aggregate(Memo)
        .rewrite::<Bump>()
        .stream(Totals)
        .projection_in_batches(size, |r| Tallies { run: RefCell::default(), runs: r.shared() })
}

/// A story's `resource` step that keeps each read of the runs written into `read`.
fn reads(read: &Rc<RefCell<Vec<Vec<Vec<Seen>>>>>) -> impl Fn(&Runs) -> bool + 'static {
    let read = read.clone();
    move |runs| {
        read.borrow_mut().push(runs.borrow().clone());
        true
    }
}

type Read = Rc<RefCell<Vec<Vec<Vec<Seen>>>>>;

#[test]
#[story]
fn a_commands_events_are_one_batch_split_by_its_size() {
    let read = Read::default();
    let t1 = Tally::at("t-1");
    Story::new()
        .when(Add { id: "t-1", ns: vec![1, 2, 3, 4] })
        .then(
            &t1,
            [
                TallyEvent::Added { n: 1 },
                TallyEvent::Added { n: 2 },
                TallyEvent::Added { n: 3 },
                TallyEvent::Added { n: 4 },
            ],
        )
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(tallies(3).build().unwrap()));
    let added = |ns: &[i64]| ns.iter().map(|n| Seen::Added(*n)).collect::<Vec<_>>();
    assert_eq!(*read.borrow(), [vec![added(&[1, 2, 3]), added(&[4])]]);
}

#[test]
#[story]
fn a_given_of_several_events_is_one_batch() {
    let read = Read::default();
    Story::new()
        .given(
            &Tally::at("t-1"),
            [TallyEvent::Added { n: 1 }, TallyEvent::Added { n: 2 }, TallyEvent::Added { n: 3 }],
        )
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(tallies(10).build().unwrap()));
    assert_eq!(*read.borrow(), [vec![vec![Seen::Added(1), Seen::Added(2), Seen::Added(3)]]]);
}

#[test]
#[story]
fn nothing_is_held_past_the_step_that_gave_it() {
    let read = Read::default();
    let t1 = Tally::at("t-1");
    Story::new()
        .given(&t1, [TallyEvent::Added { n: 1 }])
        .given(&t1, [TallyEvent::Added { n: 2 }])
        .when(Add { id: "t-1", ns: vec![3] })
        .then(&t1, [TallyEvent::Added { n: 3 }])
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(tallies(10).build().unwrap()));
    let each = vec![vec![Seen::Added(1)], vec![Seen::Added(2)], vec![Seen::Added(3)]];
    assert_eq!(*read.borrow(), [each]);
}

/// Jots a memo about a tally as it is first added to.
#[derive(Debug, Policy)]
#[policy(sources(Tally))]
struct Jotter;
impl Reacts<Tally> for Jotter {
    fn reacts_to(event: &TallyEvent) -> bool {
        matches!(event, TallyEvent::Added { n } if *n == 1)
    }
    async fn react(&self, cx: Effects, _: Trigger<Tally>) {
        let _ = cx.send(Jot { tally: "t-1" }).await;
    }
}

#[test]
#[story]
fn inputs_of_two_sources_keep_their_order_in_one_batch() {
    let read = Read::default();
    Story::new()
        .when(Add { id: "t-1", ns: vec![1, 2] })
        .then(&Tally::at("t-1"), [TallyEvent::Added { n: 1 }, TallyEvent::Added { n: 2 }])
        .then(&Memo::at("m-1"), [MemoEvent::Noted { tally: "t-1" }])
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(tallies(10).policy(|_| Jotter).build().unwrap()));
    assert_eq!(*read.borrow(), [vec![vec![Seen::Added(1), Seen::Added(2), Seen::Noted]]]);
}

/// How many totals the tally's stream held, each time its 2 was added.
type Counted = RefCell<Vec<usize>>;

/// Reads the tally's totals as its 2 is added.
#[derive(Debug, Policy)]
#[policy(sources(Tally))]
struct Reader {
    counted: Rc<Counted>,
}
impl Reacts<Tally> for Reader {
    fn reacts_to(event: &TallyEvent) -> bool {
        matches!(event, TallyEvent::Added { n } if *n == 2)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Tally>) {
        let totals = cx.entries(Totals, trigger.source.id()).await;
        self.counted.borrow_mut().push(totals.len());
    }
}

#[test]
#[story]
fn a_policy_that_reads_a_stream_reads_what_is_held_written() {
    let model = tallies(10).policy(|r| Reader { counted: r.shared() }).build().unwrap();
    Story::new()
        .when(Add { id: "t-1", ns: vec![1, 2] })
        .then(&Tally::at("t-1"), [TallyEvent::Added { n: 1 }, TallyEvent::Added { n: 2 }])
        .resource::<Counted>(|counted| *counted.borrow() == [2])
        .check_on(&InMemory::new(model));
}

/// Adds 5 to the tally a memo is about.
#[derive(Debug, Policy)]
#[policy(sources(Memo))]
struct Adder;
impl Reacts<Memo> for Adder {
    async fn react(&self, cx: Effects, _: Trigger<Memo>) {
        let _ = cx.send(Add { id: "t-1", ns: vec![Int::new(5)] }).await;
    }
}

/// Reads the totals of the tally a memo is about.
#[derive(Debug, Policy)]
#[policy(sources(Memo))]
struct Peeker {
    counted: Rc<Counted>,
}
impl Reacts<Memo> for Peeker {
    async fn react(&self, cx: Effects, _: Trigger<Memo>) {
        let totals = cx.entries(Totals, "t-1").await;
        self.counted.borrow_mut().push(totals.len());
    }
}

#[test]
#[story]
fn a_story_reads_a_held_input_in_each_order_of_the_read_and_its_writer() {
    let counted = Rc::<Counted>::default();
    let kept = counted.clone();
    let model =
        tallies(10).policy(|_| Adder).policy(move |_| Peeker { counted: kept.clone() }).build();
    Story::new()
        .when(Jot { tally: "t-1" })
        .then(&Memo::at("m-1"), [MemoEvent::Noted { tally: "t-1" }])
        .then(&Tally::at("t-1"), [TallyEvent::Added { n: 5 }])
        .check_on(&InMemory::new(model.unwrap()));
    // The read before the 5 is added, and after it, held or not.
    let mut counted = counted.take();
    counted.sort_unstable();
    assert_eq!(counted, [0, 1]);
}

#[test]
#[story]
fn a_rewrite_hands_its_rows_over_a_run_of_one_kind_at_a_time() {
    let read = Read::default();
    let t1 = Tally::at("t-1");
    // Bumped, the 0 is newly given to the tally's key: after the revision of the 1, in a run of
    // its own.
    Story::new()
        .given(&t1, [TallyEvent::Added { n: 0 }, TallyEvent::Added { n: 1 }])
        .rewrite(&t1, Bump)
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(tallies(10).build().unwrap()));
    assert_eq!(
        *read.borrow(),
        [
            vec![
                vec![Seen::Added(1)],
                vec![Seen::Rewritten(Some(1), Some(2))],
                vec![Seen::Added(1)],
            ]
        ]
    );
}

/// Bumps the tally as it is first added to.
#[derive(Debug, Policy)]
#[policy(sources(Tally))]
struct Bumper;
impl Reacts<Tally> for Bumper {
    fn reacts_to(event: &TallyEvent) -> bool {
        matches!(event, TallyEvent::Added { n } if *n == 1)
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Tally>) {
        let _ = cx.rewrite(&trigger.source, Bump).await;
    }
}

#[test]
#[story]
fn a_rewrite_hands_over_what_is_held_first() {
    let (read, recorder) = (Read::default(), Recorder::new());
    let model = tallies(10).policy(|_| Bumper).build().unwrap();
    Story::new()
        .when(Add { id: "t-1", ns: vec![1] })
        .then(&Tally::at("t-1"), [TallyEvent::Added { n: 2 }])
        .resource::<Runs>(reads(&read))
        .check_on(&InMemory::new(model).telemetry(recorder.clone()));
    let rewritten = vec![Seen::Rewritten(Some(1), Some(2))];
    assert_eq!(*read.borrow(), [vec![vec![Seen::Added(1)], rewritten]]);
    // Two batches: the held input's, handed over as the rewrite started, then the rewrite's.
    let tallies = [(DomainAttribute::Consumer, "Tallies")];
    assert_eq!(recorder.histogram(Histogram::ProjectionBatchSize, &tallies), [1, 1]);
}

#[test]
#[story]
fn a_failing_flush_fails_the_story() {
    let failure = Story::new()
        .when(Add { id: "t-1", ns: vec![1, -1] })
        .then(&Tally::at("t-1"), [TallyEvent::Added { n: 1 }, TallyEvent::Added { n: -1 }])
        .outcome_on(&InMemory::new(tallies(10).build().unwrap()))
        .unwrap_err();
    assert_eq!(
        failure.reason(),
        "a policy or projection failed: projection Tallies [t-1] ← flush (2 inputs) died: a run with a -1 is not written"
    );
}

#[test]
#[story]
fn a_batch_holds_at_least_one_input() {
    let refused = tallies(0).build().unwrap_err();
    assert_eq!(refused.problems, [DefinitionProblem::EmptyBatch { projection: "Tallies".into() }]);
    assert_eq!(
        refused.problems[0].to_string(),
        "the projection Tallies is registered in batches of 0: a batch holds at least one input"
    );
}

/// The model on a host, its projection writing into `runs` in every run.
fn hosted(runs: &Rc<Runs>) -> Host {
    let runs = runs.clone();
    let model = Model::builder("Tallies")
        .aggregate(Tally)
        .aggregate(Memo)
        .stream(Totals)
        .projection_in_batches(10, move |_| Tallies { run: RefCell::default(), runs: runs.clone() })
        .build()
        .unwrap();
    Host::builder(model).build().unwrap()
}

#[test]
#[story]
fn a_host_never_holds_a_batch() {
    let runs = Rc::<Runs>::default();
    let host = hosted(&runs);
    host.send(Add { id: "t-1", ns: vec![1, 2] }).unwrap();
    assert_eq!(*runs.borrow(), [vec![Seen::Added(1), Seen::Added(2)]]);
    host.send(Add { id: "t-1", ns: vec![3] }).unwrap();
    assert_eq!(runs.borrow().len(), 2);
}

#[test]
#[story]
fn a_projection_whose_batch_failed_is_built_afresh() {
    let runs = Rc::<Runs>::default();
    let host = hosted(&runs);
    host.send(Add { id: "t-1", ns: vec![1, -1] }).unwrap();
    let failures: Vec<String> = host.failures().iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        ["projection Tallies [t-1] ← flush (2 inputs) died: a run with a -1 is not written"]
    );
    // What the failed instance gathered went with it: the next batch writes only its own.
    host.send(Add { id: "t-1", ns: vec![2] }).unwrap();
    assert_eq!(*runs.borrow(), [vec![Seen::Added(2)]]);
}

#[test]
#[story]
fn a_run_that_failed_writes_none_of_its_stream_entries() {
    let host = hosted(&Rc::default());
    host.send(Add { id: "t-1", ns: vec![1] }).unwrap();
    host.send(Add { id: "t-1", ns: vec![2, -1] }).unwrap();
    assert_eq!(host.failures().len(), 1);
    let totals: Vec<Total> =
        host.entries(Totals, "t-1").unwrap().into_iter().map(|entry| entry.event).collect();
    assert_eq!(totals, [Total { n: Int::new(1) }]);
}

#[test]
#[story]
fn a_batch_of_two_flows_names_both_and_links_each_row() {
    let recorder = Recorder::new();
    let t1 = Tally::at("t-1");
    Story::new()
        .when(Add { id: "t-1", ns: vec![1] })
        .then(&t1, [TallyEvent::Added { n: 1 }])
        .when(Add { id: "t-1", ns: vec![2] })
        .then(&t1, [TallyEvent::Added { n: 2 }])
        .rewrite(&t1, Bump)
        .check_on(&InMemory::new(tallies(10).build().unwrap()).telemetry(recorder.clone()));
    let batches = recorder.named("Domain.projection Tallies");
    let [.., revised] = batches.as_slice() else {
        panic!("the rewrite's batch: {batches:?}");
    };
    assert_eq!(revised.attribute(DomainAttribute::Batch), Some(&2.into()));
    assert_eq!(revised.attribute(DomainAttribute::CorrelationId), None);
    let flows: AttributeValue = vec!["story:1".to_string(), "story:3".to_string()].into();
    assert_eq!(revised.attribute(DomainAttribute::CorrelationIds), Some(&flows));
    let linked: Vec<_> = revised.links.iter().map(|link| link.attributes.clone()).collect();
    let row = |flow: &str, seq: i64| {
        vec![
            (DomainAttribute::CorrelationId.into(), flow.into()),
            (DomainAttribute::Stream.into(), "Tally/t-1".into()),
            (DomainAttribute::Seq.into(), seq.into()),
        ]
    };
    assert_eq!(linked, [row("story:1", 1), row("story:3", 2)]);
}

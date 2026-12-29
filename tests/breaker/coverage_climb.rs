//! Coverage-climb tests targeting lowest-coverage modules and remaining Wave-1 mutant survivors.

use alchemy_domain_test::aggregate::{Step, Transition};
use alchemy_domain_test::host::{Host, HostError, block_on};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::telemetry::{
    AttributeKey, AttributeValue, Attributes, Counter, Histogram, Link, Meter, MetricAttributes,
    SpanContext, SpanExit, SpanId, SpanKind, SpanStart, TraceId, Tracer,
};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Handles, InMemory, Invariant,
    Message, Model, Policy, Reacts, Story, Timestamp, Trigger, rule, variants,
};
use std::borrow::Borrow;
use std::cell::Cell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn telemetry_instruments_span_ids_and_null_tracer() {
    assert_counter_and_histogram_names();
    assert_trace_and_span_ids();
    assert_drop_tracer_suppresses_callbacks();
}

fn assert_counter_and_histogram_names() {
    let counters = [
        (Counter::Commands, "domain.commands"),
        (Counter::Events, "domain.events"),
        (Counter::Runs, "domain.runs"),
        (Counter::Queries, "domain.queries"),
        (Counter::ExternalCalls, "domain.external.calls"),
    ];
    for (c, want) in counters {
        assert_eq!(c.name(), want);
        assert_eq!(c.as_ref(), want);
        assert_eq!(c.to_string(), want);
    }

    let hists = [
        (Histogram::CommandDuration, "domain.command.duration"),
        (Histogram::Lag, "domain.lag"),
        (Histogram::ProjectionBatchSize, "domain.projection.batch_size"),
    ];
    for (h, want) in hists {
        assert_eq!(h.name(), want);
        assert_eq!(h.as_ref(), want);
        assert_eq!(h.to_string(), want);
    }
}

fn assert_trace_and_span_ids() {
    let tid_s = TraceId::new("0123456789abcdef0123456789abcdef");
    let tid_from_str = TraceId::from("0123456789abcdef0123456789abcdef");
    let tid_from_string = TraceId::from(String::from("0123456789abcdef0123456789abcdef"));
    let tid_rc: Rc<str> = Rc::from("0123456789abcdef0123456789abcdef");
    assert_eq!(tid_s, TraceId::from(tid_rc));
    assert_eq!(tid_s, tid_from_str);
    assert_eq!(tid_s, tid_from_string);
    assert_eq!(tid_s.as_str(), "0123456789abcdef0123456789abcdef");
    assert_eq!(tid_s.to_string(), tid_s.as_str());
    assert_eq!(tid_s.as_ref(), tid_s.as_str());
    assert_eq!(<TraceId as Borrow<str>>::borrow(&tid_s), tid_s.as_str());

    let sid = SpanId::new("0123456789abcdef");
    let sid_rc: Rc<str> = Rc::from("0123456789abcdef");
    assert_eq!(sid, SpanId::from("0123456789abcdef"));
    assert_eq!(sid, SpanId::from(String::from("0123456789abcdef")));
    assert_eq!(sid, SpanId::from(sid_rc));
    assert_eq!(sid.as_str(), "0123456789abcdef");
    assert_eq!(sid.to_string(), sid.as_str());
    assert_eq!(sid.as_ref(), sid.as_str());
    assert_eq!(<SpanId as Borrow<str>>::borrow(&sid), sid.as_str());

    let ctx = SpanContext { trace_id: tid_s, span_id: sid, sampled: false };
    let link_debug = format!("{ctx:?}");
    assert!(link_debug.contains("0123456789abcdef"));
    let _: fn(&Link) = |l| {
        let _ = (&l.context, &l.attributes, SpanKind::Internal);
    };
}

fn assert_drop_tracer_suppresses_callbacks() {
    struct DropTracer {
        starts: Rc<Cell<usize>>,
        callbacks: Rc<Cell<usize>>,
    }
    impl Tracer for DropTracer {
        fn start(&self, _: SpanStart) -> Option<SpanContext> {
            self.starts.set(self.starts.get() + 1);
            None
        }
        fn attribute(&self, _: &SpanContext, _: AttributeKey, _: AttributeValue) {
            self.callbacks.set(self.callbacks.get() + 1);
        }
        fn event(&self, _: &SpanContext, _: &str, _: Timestamp, _: Attributes) {
            self.callbacks.set(self.callbacks.get() + 1);
        }
        fn end(&self, _: &SpanContext, _: Timestamp, _: SpanExit) {
            self.callbacks.set(self.callbacks.get() + 1);
        }
    }
    struct CountMeter {
        counts: Rc<Cell<usize>>,
        histograms: Rc<Cell<usize>>,
    }
    impl Meter for CountMeter {
        fn add(&self, _: Counter, _: u64, _: MetricAttributes) {
            self.counts.set(self.counts.get() + 1);
        }
        fn record(&self, _: Histogram, _: u64, _: MetricAttributes) {
            self.histograms.set(self.histograms.get() + 1);
        }
    }

    #[derive(Debug, Block)]
    struct Ping;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum PingEv {
        Hit,
    }
    impl Aggregate for Ping {
        type State = ();
        type Event = PingEv;
        type Commands = Hit;
        fn evolve((): (), _: &PingEv, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct Hit;
    impl Handles<Hit> for Ping {
        fn target(_: &Hit) -> String {
            "1".into()
        }
        fn decide((): &(), _: &Hit, _: &Cx<'_>) -> Result<Vec<PingEv>, Infallible> {
            Ok(vec![PingEv::Hit])
        }
    }

    let starts = Rc::new(Cell::new(0));
    let callbacks = Rc::new(Cell::new(0));
    let counts = Rc::new(Cell::new(0));
    let histograms = Rc::new(Cell::new(0));
    let model = Model::builder("TelM").aggregate(Ping).build().unwrap();
    let host = Host::builder(model)
        .tracer(DropTracer { starts: starts.clone(), callbacks: callbacks.clone() })
        .meter(CountMeter { counts: counts.clone(), histograms: histograms.clone() })
        .build()
        .unwrap();
    host.send(Hit).unwrap();
    block_on(host.settle()).unwrap();
    assert!(starts.get() >= 1);
    assert_eq!(callbacks.get(), 0, "None from start must suppress attribute/event/end");
    assert!(counts.get() >= 1);
}

#[test]
fn variants_raw_prefix_boundaries_and_debug() {
    #[derive(Clone, Debug, PartialEq, Message)]
    enum SampleEv {
        Alpha,
        Red,
        RSharp,
    }
    #[derive(Clone, Debug, PartialEq)]
    struct ManualRawMsg;
    impl Message for ManualRawMsg {
        const VARIANTS: &'static [(&'static str, &'static str)] = &[("raw", "raw"), ("", "")];
        fn tag(&self) -> &'static str {
            "raw"
        }
        fn seal(&mut self, _: &mut alchemy_domain_test::vault::Seal) {}
        fn unsealed(&self) -> Option<&str> {
            None
        }
    }
    let all = Variants::<SampleEv>::ALL;
    assert_eq!(format!("{all:?}"), "Variants::ALL");
    let copied = all;
    assert_eq!(format!("{copied:?}"), "Variants::ALL");

    let named = variants![SampleEv::Alpha];
    assert!(format!("{named:?}").contains("Alpha"));

    assert!(Variants::<SampleEv>::of(&["crate::SampleEv::r#"], |_| false).is_none());
    assert!(Variants::<SampleEv>::of(&["crate::SampleEv::red"], |_| false).is_none());
    assert!(Variants::<SampleEv>::of(&["crate::SampleEv::ab"], |_| false).is_none());
    assert!(Variants::<SampleEv>::of(&["a :: b :: Alpha"], |_| true).is_some());
    assert!(Variants::<SampleEv>::of(&["a :: b :: r#Red"], |_| true).is_some());
    assert!(Variants::<SampleEv>::of(&["a :: b :: r#RSharp"], |_| true).is_some());
    let _ = (SampleEv::Alpha, SampleEv::Red, SampleEv::RSharp);
    assert!(Variants::<ManualRawMsg>::of(&["crate::ManualRawMsg::raw"], |_| true).is_some());
    assert!(Variants::<ManualRawMsg>::of(&["crate::ManualRawMsg::r#"], |_| false).is_none());
    assert!(Variants::<ManualRawMsg>::of(&["a::r"], |_| false).is_none());
}

#[test]
fn aggregate_rules_clone_debug_and_step_accessors() {
    #[derive(Debug, Block)]
    struct BoxAgg;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct BoxState(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum BoxEv {
        Set(i64),
    }
    impl Aggregate for BoxAgg {
        type State = BoxState;
        type Event = BoxEv;
        type Commands = SetCmd;
        fn evolve(_: BoxState, e: &BoxEv, _: &Envelope<'_>) -> BoxState {
            let BoxEv::Set(v) = e;
            BoxState(*v)
        }
        fn invariants() -> Vec<Invariant<BoxState>> {
            let inv = Invariant::new("NonNeg", rule!(|s: &BoxState| s.0 >= 0));
            vec![inv.clone()]
        }
        fn transitions() -> Vec<Transition<BoxAgg>> {
            let tr = Transition::<BoxAgg>::new(
                "OnlyUp",
                rule!(|step: &Step<'_, BoxAgg>| {
                    let _ = step.command::<SetCmd>();
                    let _ = step.events();
                    step.after().0 >= step.before().0
                }),
            );
            assert!(format!("{tr:?}").contains("OnlyUp"));
            vec![tr.clone()]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct SetCmd(i64);
    impl Handles<SetCmd> for BoxAgg {
        fn target(_: &SetCmd) -> String {
            "1".into()
        }
        fn decide(_: &BoxState, c: &SetCmd, _: &Cx<'_>) -> Result<Vec<BoxEv>, Infallible> {
            Ok(vec![BoxEv::Set(c.0)])
        }
    }

    let model = Model::builder("RuleM").aggregate(BoxAgg).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.send(SetCmd(5)).unwrap();
    assert_eq!(host.state(BoxAgg::at("1")).unwrap().0, 5);
    let moved_back = host.set_clock(Timestamp::from_millis(-1));
    assert!(matches!(moved_back, Err(HostError::ClockMovedBack { .. })));
    assert!(moved_back.unwrap_err().to_string().contains("clock"));
}

#[test]
fn wave1_survivor_kills_datetime_sep_duration_and_keyed_label() {
    #[derive(Debug, Block)]
    struct AdvAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum AdvEv {
        Expected,
    }
    impl Aggregate for AdvAgg {
        type State = ();
        type Event = AdvEv;
        type Commands = PingAdv;
        fn evolve((): (), _: &AdvEv, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct PingAdv;
    impl Handles<PingAdv> for AdvAgg {
        fn target(_: &PingAdv) -> String {
            "src-1".into()
        }
        fn decide((): &(), _: &PingAdv, _: &Cx<'_>) -> Result<Vec<AdvEv>, Infallible> {
            Ok(vec![AdvEv::Expected])
        }
    }
    #[derive(Debug, Block)]
    struct KeyedPolicy;
    impl Policy for KeyedPolicy {
        type Sources = (AdvAgg,);
    }
    impl Reacts<AdvAgg> for KeyedPolicy {
        fn keys(_: &Trigger<AdvAgg>) -> Vec<To> {
            vec![To::key("other-key")]
        }
        async fn react(&self, fx: Effects, _: Trigger<AdvAgg>) {
            fx.defect::<()>(Defect::new("boom")).await;
        }
    }
    #[derive(Debug, Block)]
    struct SameKeyPolicy;
    impl Policy for SameKeyPolicy {
        type Sources = (AdvAgg,);
    }
    impl Reacts<AdvAgg> for SameKeyPolicy {
        async fn react(&self, fx: Effects, _: Trigger<AdvAgg>) {
            fx.defect::<()>(Defect::new("boom2")).await;
        }
    }
    assert_eq!(Timestamp::parse("2026-01-01X00:00:00Z"), None);
    assert_eq!(Timestamp::parse("2026-01-01_00:00:00Z"), None);

    // 53 hours = 2d 5h (distinguishes 53 % 24 == 5 from 53 / 24 == 2!)
    let err = Story::new()
        .advance(Duration::from_hours(53))
        .when(PingAdv)
        .then(AdvAgg::at("src-1"), [] as [AdvEv; 0])
        .outcome_on(&InMemory::new(Model::builder("Adv53").aggregate(AdvAgg).build().unwrap()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("2d 5h"), "expected 2d 5h in advance failure output: {err}");

    let km = Model::builder("KeyedM").aggregate(AdvAgg).policy(|_| KeyedPolicy).build().unwrap();
    let host = Host::builder(km).build().unwrap();
    host.send(PingAdv).unwrap();
    let _ = block_on(host.settle());
    let failures = host.failures();
    assert_eq!(failures.len(), 1);
    let shown = failures[0].to_string();
    assert!(shown.contains("[other-key]"), "expected [other-key] label in failure: {shown}");

    let sm =
        Model::builder("SameKeyM").aggregate(AdvAgg).policy(|_| SameKeyPolicy).build().unwrap();
    let host_same = Host::builder(sm).build().unwrap();
    host_same.send(PingAdv).unwrap();
    let _ = block_on(host_same.settle());
    let same_failures = host_same.failures();
    assert_eq!(same_failures.len(), 1);
    let shown_same = same_failures[0].to_string();
    assert!(
        !shown_same.contains("[src-1]"),
        "default key matching source_id must omit [src-1] label: {shown_same}"
    );
}

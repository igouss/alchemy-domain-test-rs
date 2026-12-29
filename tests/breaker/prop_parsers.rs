use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::story::{Expected, any_order, in_order};
use alchemy_domain_test::telemetry::SpanName;
use alchemy_domain_test::time::ClockAt;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, Story, Timestamp,
};
use proptest::prelude::*;
use std::convert::Infallible;
use std::time::Duration;

// 1. Parser fuzzing & Timestamp arithmetic properties (proptest + bolero)
// ----------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 1000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn prop_parsers_never_panic_on_arbitrary_utf8(s in "\\PC*") {
        let _ = Timestamp::parse(&s);
        let _ = ClockAt::parse(&s);
        let _ = SpanName::parse(&s);
        serde_fuzz::check(&s);
    }

    #[test]
    fn prop_near_iso_strings_never_panic(
        y in -10i32..10010,
        m in 0u32..15,
        d in 0u32..35,
        hh in 0u32..26,
        mm in 0u32..62,
        ss in 0u32..63,
        frac in "[0-9]{0,6}",
        tz in prop_oneof![Just(String::new()), Just("Z".to_string()), Just("z".to_string()), Just("+05:30".to_string()), Just("-04:00".to_string())],
    ) {
        let s = if frac.is_empty() {
            format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}{tz}")
        } else {
            format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{frac}{tz}")
        };
        let _ = Timestamp::parse(&s);
        let _ = ClockAt::parse(&s);
    }

    #[test]
    fn prop_timestamp_roundtrip_and_start_of_day(ms in Timestamp::MIN.millis()..=Timestamp::MAX.millis()) {
        let ts = Timestamp::from_millis(ms);
        let iso = ts.to_iso();
        prop_assert_eq!(Timestamp::parse(&iso), Some(ts));
        let sod = ts.start_of_day();
        prop_assert!(sod <= ts);
        prop_assert!(ts.duration_since(sod) < Duration::from_hours(24));
        prop_assert_eq!(sod.start_of_day(), sod);
        let sod_iso = sod.to_iso();
        prop_assert_eq!(sod_iso.split_once('T').map(|x| x.1), Some("00:00:00.000Z"));
        prop_assert_eq!(iso.split_once('T').map(|x| x.0), sod_iso.split_once('T').map(|x| x.0));
    }

    #[test]
    fn prop_timestamp_checked_add_sub_inverse(
        ms in -1_000_000_000_000i64..=1_000_000_000_000i64,
        delta in 0u64..=1_000_000_000_000u64,
    ) {
        let ts = Timestamp::from_millis(ms);
        let dur = Duration::from_millis(delta);
        if let Some(later) = ts.checked_add(dur) {
            prop_assert_eq!(later.checked_sub(dur), Some(ts));
            prop_assert_eq!(later.duration_since(ts), dur);
            prop_assert_eq!(ts.duration_since(later), Duration::ZERO);
        }
    }

    #[test]
    fn prop_page_options_request_bounds(
        default_take in any::<u32>(),
        max_take in any::<u32>(),
        ask_take in proptest::option::of(any::<u32>()),
        cursor in proptest::option::of("[a-z0-9]{0,8}"),
    ) {
        let mut opts = PageOptions::new();
        if let Some(t) = ask_take {
            opts = opts.take(t);
        }
        if let Some(ref c) = cursor {
            opts = opts.after(c.clone());
        }
        let req = opts.request(default_take, max_take);
        let effective_max = max_take.max(1);
        prop_assert!(req.take >= 1 && req.take <= effective_max);
        prop_assert_eq!(req.after, cursor);
    }

    #[test]
    fn prop_span_name_roundtrip_arbitrary_names(
        a in "[A-Za-z][A-Za-z0-9_]{0,12}",
        b in "[A-Za-z][A-Za-z0-9_]{0,12}",
    ) {
        use alchemy_domain_test::block::Name;
        use alchemy_domain_test::telemetry::Decider;
        let samples = [
            SpanName::Send(Decider::Aggregate { aggregate: Name::new(&a), command: Name::new(&b) }),
            SpanName::Send(Decider::Decision(Name::new(&a))),
            SpanName::Decide(Decider::Aggregate { aggregate: Name::new(&a), command: Name::new(&b) }),
            SpanName::Decide(Decider::Decision(Name::new(&a))),
            SpanName::Receipt { aggregate: Name::new(&a), command: Name::new(&b) },
            SpanName::Schedule { aggregate: Name::new(&a), command: Name::new(&b) },
            SpanName::Unschedule { aggregate: Name::new(&a) },
            SpanName::Policy(Name::new(&a)),
            SpanName::View(Name::new(&a)),
            SpanName::Projection(Name::new(&a)),
            SpanName::Saga(Name::new(&a)),
            SpanName::External { system: Name::new(&a), operation: Name::new(&b) },
            SpanName::Query(Name::new(&a)),
            SpanName::Validate(Name::new(&a)),
            SpanName::Rewrite { aggregate: Name::new(&a), rewrite: Name::new(&b) },
            SpanName::Compact { aggregate: Name::new(&a), compaction: Name::new(&b) },
            SpanName::Compaction(Name::new(&a)),
        ];
        for sn in samples {
            prop_assert_eq!(SpanName::parse(&sn.to_string()), Some(sn));
        }
    }
}

// 2. Expected<u8> differential oracle against brute-force topological matcher
// ----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Message)]
struct NumEv(u8);

#[derive(Debug, Block)]
struct NumAgg;
impl Aggregate for NumAgg {
    type State = ();
    type Event = NumEv;
    type Commands = EmitNums;
    fn evolve((): (), _: &NumEv, _: &Envelope<'_>) {}
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct EmitNums(Vec<u8>);
impl Handles<EmitNums> for NumAgg {
    fn target(_: &EmitNums) -> String {
        "n".into()
    }
    fn decide((): &(), c: &EmitNums, _: &Cx<'_>) -> Result<Vec<NumEv>, Infallible> {
        Ok(c.0.iter().copied().map(NumEv).collect())
    }
}

#[derive(Clone, Debug)]
enum Tree {
    Leaf(u8),
    Any(Vec<Tree>),
    Seq(Vec<Tree>),
}

impl Tree {
    fn to_expected(&self) -> Expected<NumEv> {
        match self {
            Tree::Leaf(v) => Expected::Event(NumEv(*v)),
            Tree::Any(items) => any_order(items.iter().map(Tree::to_expected).collect::<Vec<_>>()),
            Tree::Seq(items) => in_order(items.iter().map(Tree::to_expected).collect::<Vec<_>>()),
        }
    }

    /// Reference oracle: all valid interleavings generated directly by recursion (small trees <= 5 leaves).
    fn valid_orders(&self) -> Vec<Vec<u8>> {
        match self {
            Tree::Leaf(v) => vec![vec![*v]],
            Tree::Seq(items) => {
                let mut acc = vec![vec![]];
                for item in items {
                    let sub = item.valid_orders();
                    let mut next = Vec::new();
                    for a in &acc {
                        for b in &sub {
                            let mut combined = a.clone();
                            combined.extend_from_slice(b);
                            next.push(combined);
                        }
                    }
                    acc = next;
                }
                acc
            }
            Tree::Any(items) => {
                if items.is_empty() {
                    return vec![vec![]];
                }
                let mut acc = vec![vec![]];
                for item in items {
                    let sub = item.valid_orders();
                    let mut next = Vec::new();
                    for a in &acc {
                        for b in &sub {
                            interleave(a, b, 0, 0, &mut Vec::new(), &mut next);
                        }
                    }
                    acc = next;
                }
                acc.sort();
                acc.dedup();
                acc
            }
        }
    }
}

fn interleave(a: &[u8], b: &[u8], i: usize, j: usize, cur: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
    if i == a.len() && j == b.len() {
        out.push(cur.clone());
        return;
    }
    if i < a.len() {
        cur.push(a[i]);
        interleave(a, b, i + 1, j, cur, out);
        cur.pop();
    }
    if j < b.len() {
        cur.push(b[j]);
        interleave(a, b, i, j + 1, cur, out);
        cur.pop();
    }
}

fn arb_tree(max_leaves: usize) -> BoxedStrategy<Tree> {
    if max_leaves <= 1 {
        return (0u8..3).prop_map(Tree::Leaf).boxed();
    }
    prop_oneof![
        (0u8..3).prop_map(Tree::Leaf),
        (0u8..3, 0u8..3, 0u8..3).prop_map(|(a, b, c)| Tree::Any(vec![
            Tree::Leaf(a),
            Tree::Seq(vec![Tree::Leaf(b), Tree::Leaf(c)])
        ])),
        (0u8..3, 0u8..3, 0u8..3, 0u8..3).prop_map(|(a, b, c, d)| {
            Tree::Any(vec![
                Tree::Seq(vec![Tree::Leaf(a), Tree::Leaf(b)]),
                Tree::Seq(vec![Tree::Leaf(c), Tree::Leaf(d)]),
            ])
        }),
        (0u8..3, 0u8..3, 0u8..3).prop_map(|(a, b, c)| Tree::Seq(vec![
            Tree::Leaf(a),
            Tree::Any(vec![Tree::Leaf(b), Tree::Leaf(c)])
        ])),
        Just(Tree::Any(vec![])),
        Just(Tree::Seq(vec![])),
    ]
    .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 250, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn prop_expected_matches_reference_interleaving_oracle(
        tree in arb_tree(4),
        actual in prop::collection::vec(0u8..3, 0..=4),
    ) {
        let model = Model::builder("ExpProp").aggregate(NumAgg).build().unwrap();
        let leaves_empty = matches!(&tree, Tree::Any(v) | Tree::Seq(v) if v.is_empty());
        let expected_ok = if leaves_empty { false } else { tree.valid_orders().contains(&actual) };
        let story_res = Story::new()
            .when(EmitNums(actual.clone()))
            .then(NumAgg::at("n"), vec![tree.to_expected()])
            .outcome_on(&InMemory::new(model));
        prop_assert_eq!(
            story_res.is_ok(),
            expected_ok,
            "mismatch for tree={:?} actual={:?}: oracle={} story={:?}",
            tree,
            actual,
            expected_ok,
            story_res
        );
    }
}

#[cfg(feature = "serde")]
mod serde_fuzz {
    pub(super) fn check(s: &str) {
        let quoted = serde_json::to_string(s).unwrap();
        let _ = serde_json::from_str::<alchemy_domain_test::Timestamp>(&quoted);
    }
}

#[cfg(not(feature = "serde"))]
mod serde_fuzz {
    pub(super) fn check(_: &str) {}
}

// ----------------------------------------------------------------------------

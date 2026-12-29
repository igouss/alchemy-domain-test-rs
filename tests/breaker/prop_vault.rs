use alchemy_domain_test::host::{Host, HostError};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Exit, Handles, Message, Model, Redacted,
};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::convert::Infallible;

// 3. Nested Message containers with Sealed::plain auto-sealing
// ----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Message)]
struct NestedSealed {
    opt: Option<Sealed<String>>,
    res: Result<Sealed<String>, Sealed<String>>,
    vec: Vec<Sealed<String>>,
    vd: VecDeque<Sealed<String>>,
    map: BTreeMap<String, Sealed<String>>,
    set: BTreeSet<String>,
    red: Redacted<Sealed<String>>,
    bx: Box<Sealed<String>>,
    tup: (Sealed<String>, Option<Sealed<String>>),
}

#[derive(Debug, Block)]
struct NestedAgg;
#[derive(Clone, Debug, Default, PartialEq, Message)]
struct NestedState {
    latest: Option<NestedSealed>,
    ever_plain: bool,
}
#[derive(Clone, Debug, PartialEq, Message)]
enum NestedEv {
    Saved(Box<NestedSealed>),
    PlainLeak,
}
impl Aggregate for NestedAgg {
    type State = NestedState;
    type Event = NestedEv;
    type Commands = SaveNested;
    fn evolve(mut s: NestedState, e: &NestedEv, _: &Envelope<'_>) -> NestedState {
        match e {
            NestedEv::Saved(n) => s.latest = Some((**n).clone()),
            NestedEv::PlainLeak => s.ever_plain = true,
        }
        s
    }
}
#[derive(Clone, Debug, PartialEq, Message, Command)]
struct SaveNested(NestedSealed);
impl Handles<SaveNested> for NestedAgg {
    fn target(_: &SaveNested) -> String {
        "x".into()
    }
    fn decide(_: &NestedState, c: &SaveNested, _: &Cx<'_>) -> Result<Vec<NestedEv>, Infallible> {
        let mut out = vec![];
        if c.0.unsealed().is_some() {
            out.push(NestedEv::PlainLeak);
        }
        out.push(NestedEv::Saved(Box::new(c.0.clone())));
        Ok(out)
    }
}

#[derive(Query)]
#[query(output = Option<String>)]
struct OpenNestedSample;
impl Answers<OpenNestedSample> for OpenNestedSample {
    fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<Option<String>, Infallible> {
        let val = ask.world().state(NestedAgg::at("x")).latest.and_then(|n| ask.open(&n.bx));
        Exit::Success(val)
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 150, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn prop_nested_sealed_containers_always_sealed_and_shreddable(
        subj in "[a-z]{1,6}",
        vals in prop::collection::vec("[a-z0-9]{0,8}", 1..=4),
        is_ok in any::<bool>(),
    ) {
        let mk_plain = |v: &str| Sealed::plain(subj.clone(), v.to_string());
        let first = vals[0].clone();
        let payload = NestedSealed {
            opt: Some(mk_plain(&first)),
            res: if is_ok { Ok(mk_plain(&first)) } else { Err(mk_plain(&first)) },
            vec: vals.iter().map(|v| mk_plain(v)).collect(),
            vd: vals.iter().map(|v| mk_plain(v)).collect(),
            map: vals.iter().enumerate().map(|(i, v)| (format!("k{i}"), mk_plain(v))).collect(),
            set: vals.iter().cloned().collect(),
            red: Redacted::new(mk_plain(&first)),
            bx: Box::new(mk_plain(&first)),
            tup: (mk_plain(&first), Some(mk_plain(&first))),
        };
        let model = Model::builder("NestedPropM")
            .aggregate(NestedAgg)
            .query(OpenNestedSample, |_| OpenNestedSample)
            .build()
            .unwrap();
        let host = Host::builder(model).build().unwrap();
        host.send(SaveNested(payload)).unwrap();
        let st = host.state(NestedAgg::at("x")).unwrap();
        prop_assert!(!st.ever_plain);
        prop_assert!(st.latest.as_ref().unwrap().unsealed().is_none());
        prop_assert_eq!(host.query(OpenNestedSample, ()).unwrap(), Some(first));
        host.shred(&subj).unwrap();
        prop_assert_eq!(host.query(OpenNestedSample, ()).unwrap(), None);
        // Permanent shred blocks subsequent command with same subject
        let err = host.send(SaveNested(NestedSealed {
            opt: None,
            res: Ok(mk_plain("again")),
            vec: vec![],
            vd: VecDeque::new(),
            map: BTreeMap::new(),
            set: BTreeSet::new(),
            red: Redacted::new(mk_plain("again")),
            bx: Box::new(mk_plain("again")),
            tup: (mk_plain("again"), None),
        }));
        prop_assert!(matches!(err, Err(HostError::Defect(_))));
    }
}

// ----------------------------------------------------------------------------

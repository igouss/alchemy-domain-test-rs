use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::host::{Caller, Host, HostError, SendOptions};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::rewrite::{Compaction, Rewrite};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Exit, Fold, Folds, Handles, InMemory,
    Invariant, Message, Model, Story, Timestamp, View, rule,
};
use std::convert::Infallible;

// 11. Host validated reads, query missing context, and WireDriver full paths
// ----------------------------------------------------------------------------

#[test]
fn host_query_missing_context_and_view_validation() {
    #[derive(Clone, Debug, PartialEq, Message)]
    struct Actor(String);
    impl alchemy_domain_test::RequestContext for Actor {}
    #[derive(Clone, Debug, PartialEq, Message)]
    struct Denied;

    #[derive(Debug, Block)]
    struct SecretAgg;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum SEvent {
        Set(i64),
    }
    impl Aggregate for SecretAgg {
        type State = ();
        type Event = SEvent;
        type Commands = SetS;
        fn evolve((): (), _: &SEvent, _: &Envelope<'_>) {}
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    #[command(context = Actor)]
    struct SetS(i64);
    impl Handles<SetS> for SecretAgg {
        fn target(_: &SetS) -> String {
            "s".into()
        }
        fn decide((): &(), c: &SetS, _: &Cx<'_, Actor>) -> Result<Vec<SEvent>, Infallible> {
            Ok(vec![SEvent::Set(c.0)])
        }
    }
    #[derive(Debug, View)]
    #[view(sources(SecretAgg), state = i64, context = Actor, rejection = Denied)]
    struct GuardedView;
    impl Folds<SecretAgg> for GuardedView {
        fn fold(_: i64, f: &Fold<'_, SecretAgg>) -> i64 {
            let SEvent::Set(n) = f.event;
            *n
        }
    }
    struct Guard;
    impl alchemy_domain_test::read::Validates<GuardedView> for Guard {
        fn validate(
            &self,
            req: &alchemy_domain_test::read::ReadRequest<'_, Actor>,
            _: Option<&i64>,
        ) -> Result<(), Denied> {
            if req.context().0 == "admin" { Ok(()) } else { Err(Denied) }
        }
    }
    #[derive(Query)]
    #[query(output = i64, context = Actor)]
    struct AskActor;
    impl Answers<AskActor> for AskActor {
        fn answer(&self, (): &(), ask: &Ask<'_, Actor>) -> Exit<i64, Infallible> {
            Exit::Success(i64::try_from(ask.context().0.len()).unwrap())
        }
    }

    let model = Model::builder("GuardM")
        .aggregate(SecretAgg)
        .view(GuardedView.validated_by(|_| Guard))
        .query(AskActor, |_| AskActor)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    let admin = Caller::new().provide(Actor("admin".into()));
    let guest = Caller::new().provide(Actor("bob".into()));

    // Missing context dies
    assert!(matches!(host.send(SetS(7)), Err(HostError::Defect(_))));
    assert!(matches!(host.query(AskActor, ()), Err(HostError::Defect(_))));
    // With context succeeds
    host.send_with(SetS(7), SendOptions::id("c1").by(admin.clone())).unwrap();
    assert_eq!(host.query_as(AskActor, (), &admin).unwrap(), 5);
    assert_eq!(host.view_as(GuardedView, "s", &admin).unwrap(), Some(7));
    assert!(matches!(host.view_as(GuardedView, "s", &guest), Err(HostError::Rejected(Denied))));
    // Internal host.view bypasses validation
    assert_eq!(host.view(GuardedView, "s").unwrap(), Some(7));
}

// ----------------------------------------------------------------------------
// 12. Story::each & Story::quietly
// ----------------------------------------------------------------------------

#[test]
fn story_each_and_quietly() {
    #[derive(Debug, Block)]
    struct Note;
    #[derive(Clone, Debug, PartialEq, Message)]
    enum NoteEvent {
        Wrote(i64),
    }
    impl Aggregate for Note {
        type State = Vec<i64>;
        type Event = NoteEvent;
        type Commands = WriteNote;
        fn evolve(mut s: Vec<i64>, e: &NoteEvent, _: &Envelope<'_>) -> Vec<i64> {
            let NoteEvent::Wrote(n) = e;
            s.push(*n);
            s
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct WriteNote(i64);
    impl Handles<WriteNote> for Note {
        fn target(_: &WriteNote) -> String {
            "n".into()
        }
        fn decide(_: &Vec<i64>, c: &WriteNote, _: &Cx<'_>) -> Result<Vec<NoteEvent>, Infallible> {
            Ok(vec![NoteEvent::Wrote(c.0)])
        }
    }

    let model = Model::builder("QuietM").aggregate(Note).build().unwrap();
    Story::new()
        .each([1i64, 2, 3], |s, n| s.when(WriteNote(n)).then(Note::at("n"), [NoteEvent::Wrote(n)]))
        .quietly()
        .when(WriteNote(99))
        .state(Note::at("n"), vec![1, 2, 3, 99])
        .check_on(&InMemory::new(model));
}

// ----------------------------------------------------------------------------
// 13. Coverage chase: Page<Sealed>, Timestamp serde ints, WireDriver contexts,
//     Vault::shred_for_reuse/Sealed::reused, verify::step catching paths
// ----------------------------------------------------------------------------

#[test]
fn page_message_seals_and_detects_unsealed_entries() {
    use alchemy_domain_test::query::Page;
    let empty: Page<Sealed<String>> = Page::default();
    assert_eq!(empty.tag(), "Page");
    assert_eq!(empty.unsealed(), None);
    let page =
        Page { entries: vec![Sealed::<String>::plain("alice", "s")], cursor: Some("c".into()) };
    assert_eq!(page.unsealed(), Some("alice"));
    let sealed = Effects::settle(page);
    assert_eq!(sealed.unsealed(), None);
}

#[test]
fn vault_reused_and_subject_shredded_subject() {
    use alchemy_domain_test::vault::Vault;
    let mut v = Vault::default();
    let s0 = v.seal::<String>("alice", "v0").unwrap();
    v.shred("alice");
    let err = v.seal::<String>("alice", "v1").unwrap_err();
    assert_eq!(err.subject(), "alice");
    v.shred_for_reuse("alice");
    let s1 = v.seal::<String>("alice", "v1").unwrap();
    assert_eq!(s1, Sealed::in_test("alice", "v1").reused(1));
    assert_eq!(v.open(&s0), None);
    assert_eq!(v.open(&s1), Some("v1".into()));
    // Sealed::reused on plain is a no-op
    let p = Sealed::<String>::plain("alice", "raw").reused(5);
    assert!(p.is_plain());
}

#[test]
fn verify_step_catching_paths_and_decision_invariants() {
    use alchemy_domain_test::verify::{
        check_compaction_step_catching, check_decision_invariants, check_decision_step_catching,
        check_rewrite_step_catching,
    };

    #[derive(Debug, Block)]
    struct BoxA;
    #[derive(Clone, Debug, Default, PartialEq, Message)]
    struct BoxS(i64);
    #[derive(Clone, Debug, PartialEq, Message)]
    enum BoxE {
        Set(i64),
    }
    impl Aggregate for BoxA {
        type State = BoxS;
        type Event = BoxE;
        type Commands = ();
        fn evolve(_: BoxS, e: &BoxE, _: &Envelope<'_>) -> BoxS {
            let BoxE::Set(n) = e;
            BoxS(*n)
        }
        fn invariants() -> Vec<Invariant<BoxS>> {
            vec![Invariant::new("Pos", rule!(|s| s.0 >= 0))]
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Command)]
    struct BoxC(i64);
    #[derive(Debug, Block)]
    struct BoxD;
    impl Decision for BoxD {
        type Command = BoxC;
        type Reads = (Slot<BoxA>, Slot<BoxA>);
        fn reads(_: &BoxC) -> (String, String) {
            ("a".into(), "b".into())
        }
        fn decide((a, _): &mut Self::Reads, c: &BoxC, _: &Cx<'_>) -> Result<(), Infallible> {
            fn decide_boom() -> ! {
                panic!("decide boom");
            }
            if c.0 == -99 {
                decide_boom();
            }
            a.record(BoxE::Set(c.0));
            Ok(())
        }
    }
    #[derive(Clone, Debug, PartialEq, Message, Block)]
    struct BoxR;
    impl Rewrite for BoxR {
        type Aggregate = BoxA;
        fn event(&self, e: &BoxE, _: &Envelope<'_>) -> Option<BoxE> {
            let BoxE::Set(n) = e;
            assert!(*n != -99, "rewrite boom");
            Some(e.clone())
        }
    }
    #[derive(Debug, Block)]
    struct BoxCmp;
    impl Compaction for BoxCmp {
        type Aggregate = BoxA;
        fn rollup(s: &BoxS, _: &str, _: u64) -> Vec<BoxE> {
            assert!(s.0 != -99, "compact boom");
            vec![BoxE::Set(s.0)]
        }
    }

    let services = Services::default();
    let cx = Cx::new(Timestamp::from_millis(0), "c1", &services);
    assert!(check_decision_invariants::<BoxD>(&(BoxS(1), BoxS(2))).is_ok());
    assert!(check_decision_invariants::<BoxD>(&(BoxS(1), BoxS(-1))).is_err());
    assert!(check_decision_step_catching::<BoxD>(&(BoxS(1), BoxS(2)), &BoxC(3), &cx).is_ok());
    assert!(
        check_decision_step_catching::<BoxD>(&(BoxS(1), BoxS(2)), &BoxC(-99), &cx)
            .unwrap_err()
            .is_panic()
    );
    assert!(
        check_rewrite_step_catching(&BoxR, "a", &[BoxE::Set(1)], Timestamp::from_millis(0)).is_ok()
    );
    assert!(
        check_rewrite_step_catching(&BoxR, "a", &[BoxE::Set(-99)], Timestamp::from_millis(0))
            .unwrap_err()
            .is_panic()
    );
    assert!(
        check_compaction_step_catching::<BoxCmp>(&BoxS(5), "a", 1, Timestamp::from_millis(0))
            .is_ok()
    );
    assert!(
        check_compaction_step_catching::<BoxCmp>(&BoxS(-99), "a", 1, Timestamp::from_millis(0))
            .unwrap_err()
            .is_panic()
    );
    // Lossy compaction with broken invariant (rollup returns state violating Pos)
    assert!(
        check_compaction_step_catching::<BoxCmp>(&BoxS(-5), "a", 1, Timestamp::from_millis(0))
            .is_err()
    );
}

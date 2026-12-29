//! Rug #3: Proc-macro hygiene, shadowed prelude/primitives, raw identifiers, generics, lifetimes,
//! and zero-variant enums.

#[test]
fn derive_hygiene_survives_shadowed_prelude_and_primitives() {
    shadow_test_module::run();
}

mod shadow_test_module {
    use std::marker::PhantomData;

    #[derive(Debug)]
    struct Result;
    #[derive(Debug)]
    struct Option;
    #[derive(Debug)]
    struct Vec;
    #[derive(Debug)]
    struct String;
    #[derive(Debug)]
    struct Box;
    #[derive(Debug)]
    struct Default;
    #[derive(Debug)]
    struct Clone;
    #[derive(Debug)]
    struct Debug;
    #[derive(Debug)]
    struct Infallible;

    #[derive(
        std::clone::Clone,
        std::fmt::Debug,
        std::cmp::PartialEq,
        alchemy_domain_test::Message,
        alchemy_domain_test::Command,
    )]
    struct PingCmd {
        r#type: std::string::String,
        r#match: i64,
    }

    #[derive(
        std::clone::Clone, std::fmt::Debug, std::cmp::PartialEq, alchemy_domain_test::Message,
    )]
    enum RawEv {
        r#Type { r#match: std::string::String },
        r#Match(std::string::String),
    }

    #[derive(
        std::clone::Clone, std::fmt::Debug, std::cmp::PartialEq, alchemy_domain_test::Message,
    )]
    enum VoidEv {}

    #[derive(std::fmt::Debug, alchemy_domain_test::Block)]
    struct ShadowAgg;
    impl alchemy_domain_test::Aggregate for ShadowAgg {
        type State = ();
        type Event = RawEv;
        type Commands = ();
        fn evolve((): (), _: &RawEv, _: &alchemy_domain_test::Envelope<'_>) {}
    }

    #[derive(std::fmt::Debug, alchemy_domain_test::Block)]
    #[block(name = "RenamedView")]
    struct ShadowView;

    #[derive(std::fmt::Debug, alchemy_domain_test::query::Query)]
    #[query(input = std::string::String, output = i64)]
    struct ShadowQuery;

    #[derive(std::fmt::Debug, alchemy_domain_test::stream::Stream)]
    #[stream(event = RawEv)]
    struct ShadowStream;

    #[derive(std::fmt::Debug, alchemy_domain_test::projection::Projection)]
    #[projection(sources(ShadowAgg), writes(ShadowStream))]
    struct ShadowProj;
    impl alchemy_domain_test::projection::Projects<ShadowAgg> for ShadowProj {
        fn project(
            &mut self,
            _: &alchemy_domain_test::Fold<'_, ShadowAgg>,
            _: &mut alchemy_domain_test::stream::StreamWrites,
        ) -> std::result::Result<(), alchemy_domain_test::Defect> {
            std::result::Result::Ok(())
        }
    }

    #[derive(std::fmt::Debug, alchemy_domain_test::Policy)]
    #[policy(sources(ShadowAgg))]
    struct ShadowPolicy;
    impl alchemy_domain_test::Reacts<ShadowAgg> for ShadowPolicy {
        fn react(
            &self,
            _: alchemy_domain_test::Effects,
            _: alchemy_domain_test::Trigger<ShadowAgg>,
        ) -> impl std::future::Future<Output = ()> {
            std::future::ready(())
        }
    }

    #[derive(std::fmt::Debug, alchemy_domain_test::saga::Saga)]
    #[saga(input = i64, output = std::string::String)]
    struct ShadowSaga;

    #[derive(std::fmt::Debug, alchemy_domain_test::saga::Signal)]
    #[signal(value = i64)]
    struct ShadowSignal;

    #[derive(
        std::clone::Clone, std::fmt::Debug, std::cmp::PartialEq, alchemy_domain_test::Message,
    )]
    struct GenericWrap<T>(T);

    #[derive(
        std::clone::Clone, std::fmt::Debug, std::cmp::PartialEq, alchemy_domain_test::Message,
    )]
    struct BorrowedMsg<'a>(&'a ::core::primitive::str);

    #[derive(std::fmt::Debug, alchemy_domain_test::Block)]
    struct PhantomBlock<'a>(PhantomData<&'a ()>);

    #[alchemy_domain_test::story]
    pub(super) fn run() {
        let _ = (Result, Option, Vec, String, Box, Default, Clone, Debug, Infallible);
        let _ = (ShadowAgg, ShadowView, ShadowQuery, ShadowStream, ShadowProj, ShadowPolicy);
        let _ = (ShadowSaga, ShadowSignal);

        let cmd = PingCmd { r#type: "ok", r#match: 42 };
        assert_eq!(alchemy_domain_test::Message::tag(&cmd), "PingCmd");
        let raw = RawEv::r#Match("sam");
        assert_eq!(alchemy_domain_test::Message::tag(&raw), "Match");
        let raw_named = RawEv::r#Type { r#match: "m" };
        assert_eq!(alchemy_domain_test::Message::tag(&raw_named), "Type");
        let wrapped = GenericWrap(7i64);
        assert_eq!(alchemy_domain_test::Message::tag(&wrapped), "GenericWrap");
        let lt_msg: BorrowedMsg<'static> = BorrowedMsg("hi");
        assert_eq!(alchemy_domain_test::Message::tag(&lt_msg), "BorrowedMsg");
        assert_eq!(<PhantomBlock<'static> as alchemy_domain_test::Block>::NAME, "PhantomBlock");
        let on = alchemy_domain_test::variants![RawEv::r#Type, RawEv::r#Match];
        assert!(format!("{on:?}").contains("Type"));
        let r = alchemy_domain_test::rule!(|x: &i64| *x >= 0);
        assert!(r.source().contains('x'));
        let _: fn(VoidEv) = |v| match v {};
    }
}

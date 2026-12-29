use alchemy_domain_test::driver::{WireDriver, WireTransport};
use alchemy_domain_test::query::Query;
use alchemy_domain_test::{Command, Defect, Message, Story, Verify, act};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn wire_driver_malformed_responses_never_panic() {
    use alchemy_domain_test::driver::{NoRejection, WireDriver, WireTransport};

    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    struct WireCmd {
        n: i64,
    }
    #[derive(Query)]
    #[query(input = (), output = i64)]
    struct WireQ;

    struct FixedTransport(Vec<u8>);
    impl WireTransport for FixedTransport {
        type Config = Vec<u8>;
        fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self(cfg.clone())))
        }
        fn call(&mut self, _: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
            std::future::ready(Ok(self.0.clone()))
        }
    }

    let payloads: Vec<Vec<u8>> = vec![
        vec![],
        vec![0xff, 0xfe, 0xfd],
        b"{invalid json".to_vec(),
        b"null".to_vec(),
        b"{}".to_vec(),
        b"{\"status\":\"unknown\"}".to_vec(),
        b"{\"status\":\"rejected\",\"rejection\":{\"unexpected\":true}}".to_vec(),
        b"{\"outcome\":\"rejected\",\"tag\":\"Bad\",\"value\":{}}".to_vec(),
    ];
    for bytes in payloads {
        let drv = WireDriver::<FixedTransport>::new(bytes.clone())
            .infallible_command::<WireCmd>()
            .query::<WireQ, NoRejection>(WireQ);
        let _ = Story::new().when(WireCmd { n: 1 }).replied(()).outcome_on(&drv);
        let drv2 = WireDriver::<FixedTransport>::new(bytes)
            .infallible_command::<WireCmd>()
            .query::<WireQ, NoRejection>(WireQ);
        let _ = Story::new().query(WireQ, (), 0).outcome_on(&drv2);
    }
}

#[test]
fn wire_driver_full_protocol_errors_and_edges() {
    use alchemy_domain_test::driver::{FromJson, NoRejection, WireDriver, WireTransport};

    #[derive(Clone, Debug, PartialEq, Message, serde::Serialize, serde::Deserialize)]
    struct WRej(String);
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    #[command(reply = i64, rejection = WRej)]
    struct WCmd(i64);
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    struct UnregCmd;
    #[derive(Query)]
    #[query(input = i64, output = i64, rejection = WRej)]
    struct WQ;
    #[derive(Query)]
    #[query(output = i64)]
    struct UnregQ;
    #[derive(Query)]
    #[query(output = i64)]
    struct InfQ;

    struct Scripted(Vec<u8>);
    impl WireTransport for Scripted {
        type Config = Vec<u8>;
        fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self(cfg.clone())))
        }
        fn call(&mut self, _: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
            std::future::ready(Ok(self.0.clone()))
        }
    }

    let drv_ok = WireDriver::<Scripted>::new(br#"{"status":"ok","value":42}"#.to_vec())
        .command::<WCmd>()
        .query::<WQ, FromJson>(WQ);
    Story::new().when(WCmd(1)).replied(42).query(WQ, 7, 42).check_on(&drv_ok);

    let drv_rej = WireDriver::<Scripted>::new(br#"{"status":"rejected","value":"nope"}"#.to_vec())
        .command::<WCmd>()
        .query::<WQ, FromJson>(WQ);
    Story::new()
        .when(WCmd(1))
        .rejected(WRej("nope".into()))
        .query_rejected(WQ, 7)
        .rejected(WRej("nope".into()))
        .check_on(&drv_rej);

    // Defect response (both string and object value)
    let drv_def1 = WireDriver::<Scripted>::new(br#"{"status":"defect","value":"boom"}"#.to_vec())
        .command::<WCmd>();
    assert!(Story::new().when(WCmd(1)).replied(0).outcome_on(&drv_def1).is_err());

    let drv_def2 =
        WireDriver::<Scripted>::new(br#"{"status":"defect","value":{"code":500}}"#.to_vec())
            .command::<WCmd>();
    assert!(Story::new().when(WCmd(1)).replied(0).outcome_on(&drv_def2).is_err());

    // Unregistered command & query
    let drv_empty = WireDriver::<Scripted>::new(br#"{"status":"ok","value":0}"#.to_vec());
    assert!(Story::new().when(UnregCmd).replied(()).outcome_on(&drv_empty).is_err());
    assert!(Story::new().query(UnregQ, (), 0).outcome_on(&drv_empty).is_err());

    // advance(Duration::MAX) overflows u64 ms cleanly as a failure
    assert!(Story::new().advance(Duration::MAX).outcome_on(&drv_empty).is_err());

    // Rejection on NoRejection query dies cleanly
    let drv_inf = WireDriver::<Scripted>::new(br#"{"status":"rejected","value":"oops"}"#.to_vec())
        .query::<InfQ, NoRejection>(InfQ);
    assert!(Story::new().query(InfQ, (), 0).outcome_on(&drv_inf).is_err());
}

#[test]
fn wire_driver_contexts_and_error_paths() {
    use alchemy_domain_test::driver::{
        ContextEncodeError, NoRejection, WireContext, WireDriver, WireTransport,
    };
    use alchemy_domain_test::model::Services;

    #[derive(Clone, Debug, PartialEq, Message, serde::Serialize, serde::Deserialize)]
    struct CtxA(String);
    impl alchemy_domain_test::RequestContext for CtxA {}
    #[derive(Clone, Debug, PartialEq, Message, serde::Serialize, serde::Deserialize)]
    struct CtxB(i32);
    impl alchemy_domain_test::RequestContext for CtxB {}

    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    #[command(reply = i64, context = (CtxA, CtxB))]
    struct CtxCmd;
    #[derive(Query)]
    #[query(output = i64, context = CtxA)]
    struct CtxQ;
    #[derive(Clone, Debug, PartialEq, Message, serde::Serialize, serde::Deserialize)]
    struct NumRej(i64);
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    #[command(rejection = NumRej)]
    struct RejCmd;

    struct Echo(Vec<u8>);
    impl WireTransport for Echo {
        type Config = Vec<u8>;
        fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self(cfg.clone())))
        }
        fn call(&mut self, _: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
            std::future::ready(Ok(self.0.clone()))
        }
    }

    // WireContext error Display + Error::source
    let empty_svc = Services::default();
    let missing = <CtxA as WireContext>::encode_from(&empty_svc).unwrap_err();
    assert!(std::error::Error::source(&missing).is_some());
    assert_ne!(missing.to_string(), "");
    let enc_err = ContextEncodeError::Encode(Defect::new("bad json"));
    assert!(std::error::Error::source(&enc_err).is_some());
    assert_ne!(enc_err.to_string(), "");

    // WireDriver Debug
    let drv = WireDriver::<Echo>::new(br#"{"status":"ok","value":9}"#.to_vec())
        .infallible_command::<CtxCmd>()
        .query::<CtxQ, NoRejection>(CtxQ);
    assert!(format!("{drv:?}").contains("WireDriver"));

    // Tuple context & single context over WireDriver
    Story::new()
        .provide((CtxA("u".into()), CtxB(7)))
        .when(CtxCmd)
        .replied(9)
        .provide(CtxA("u".into()))
        .query(CtxQ, (), 9)
        .check_on(&drv);

    // Bad ok payload decode & bad rejection payload decode
    let drv_bad_ok = WireDriver::<Echo>::new(br#"{"status":"ok","value":"not-an-int"}"#.to_vec())
        .infallible_command::<CtxCmd>();
    assert!(
        Story::new()
            .provide((CtxA("u".into()), CtxB(7)))
            .when(CtxCmd)
            .replied(0)
            .outcome_on(&drv_bad_ok)
            .is_err()
    );

    let drv_bad_rej = WireDriver::<Echo>::new(br#"{"status":"rejected","value":"oops"}"#.to_vec())
        .command::<RejCmd>();
    assert!(Story::new().when(RejCmd).rejected(NumRej(0)).outcome_on(&drv_bad_rej).is_err());

    // set_clock receiving Defect / Rejected
    let drv_clock_def =
        WireDriver::<Echo>::new(br#"{"status":"defect","value":"no clock"}"#.to_vec());
    assert!(Story::new().clock("2026-01-01T00:00:00Z").outcome_on(&drv_clock_def).is_err());
    let drv_clock_rej =
        WireDriver::<Echo>::new(br#"{"status":"rejected","value":"nope"}"#.to_vec());
    assert!(Story::new().clock("2026-01-01T00:00:00Z").outcome_on(&drv_clock_rej).is_err());
}

#[test]
fn wire_driver_unit_context_omitted_and_declares_verified() {
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    struct PingCmd;
    #[derive(Clone, Debug, PartialEq, Message, serde::Serialize, serde::Deserialize)]
    struct MyCtx(String);
    impl alchemy_domain_test::RequestContext for MyCtx {}
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    #[command(context = MyCtx)]
    struct CtxCmd;

    struct InspectTransport(Rc<Cell<bool>>);
    impl WireTransport for InspectTransport {
        type Config = Rc<Cell<bool>>;
        fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self(cfg.clone())))
        }
        fn call(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
            let text = std::str::from_utf8(request).unwrap();
            if text.contains("\"PingCmd\"") && text.contains("\"context\"") {
                self.0.set(true);
            }
            if text.contains("\"bad\"") {
                return std::future::ready(
                    Ok(br#"{"status":"defect","value":"bad ctx"}"#.to_vec()),
                );
            }
            std::future::ready(Ok(br#"{"status":"ok","value":null}"#.to_vec()))
        }
    }

    let seen_ctx_field = Rc::new(Cell::new(false));
    let drv = WireDriver::<InspectTransport>::new(seen_ctx_field.clone())
        .infallible_command::<PingCmd>()
        .infallible_command::<CtxCmd>();
    Story::new().when(PingCmd).replied(()).check_on(&drv);
    assert!(!seen_ctx_field.get(), "unit WireContext must omit context field");

    let res = Verify::driver(&drv)
        .commands([act(CtxCmd)])
        .provide(MyCtx("ok".into()))
        .provide(MyCtx("bad".into()))
        .depth(1)
        .walks(0, 0)
        .run();
    let msg = res.unwrap_err().message().to_string();
    assert!(
        msg.contains("bad ctx"),
        "expected defect from second MyCtx via declares(), got: {msg}"
    );
}

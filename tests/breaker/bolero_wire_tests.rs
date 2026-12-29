use alchemy_domain_test::driver::{FromJson, NoRejection, WireDriver, WireTransport};
use alchemy_domain_test::query::Query;
use alchemy_domain_test::{Command, Defect, Message, Story};

// 4. Bolero fuzzing of WireDriver responses
// ----------------------------------------------------------------------------

#[test]
fn bolero_fuzz_wire_driver_bytes() {
    #[derive(Clone, Debug, PartialEq, Message, Command, serde::Serialize, serde::Deserialize)]
    #[command(reply = i64, rejection = String)]
    struct FuzzCmd(i64);
    #[derive(Query)]
    #[query(output = String, rejection = String)]
    struct FuzzQ;
    #[derive(Query)]
    #[query(output = i64)]
    struct FuzzInfQ;

    struct RawTransport(Vec<u8>);
    impl WireTransport for RawTransport {
        type Config = Vec<u8>;
        fn start(cfg: &Self::Config) -> impl Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self(cfg.clone())))
        }
        fn call(&mut self, _: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
            std::future::ready(Ok(self.0.clone()))
        }
    }

    bolero::check!().with_type::<Vec<u8>>().for_each(|bytes| {
        let drv = WireDriver::<RawTransport>::new(bytes.clone())
            .command::<FuzzCmd>()
            .query::<FuzzQ, FromJson>(FuzzQ)
            .query::<FuzzInfQ, NoRejection>(FuzzInfQ);
        let _ = Story::new().when(FuzzCmd(1)).replied(0).outcome_on(&drv);
        let _ = Story::new().query(FuzzQ, (), String::new()).outcome_on(&drv);
        let _ = Story::new().query(FuzzInfQ, (), 0).outcome_on(&drv);
    });
}

// ----------------------------------------------------------------------------

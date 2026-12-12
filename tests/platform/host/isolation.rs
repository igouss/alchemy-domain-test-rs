//! Two models, each on a host of its own (Isolation.test.ts): they keep separate data and separate
//! saga runs, though their blocks are the same.

use super::customers::{Customer, CustomerDashboard, CustomerState, Dashboard, Register};
use super::sagas::{accounts, balance, input};
use super::{Bank, settle};
use alchemy_domain_test::host::block_on;
use alchemy_domain_test::prelude::*;
use bank_domain::ExecuteTransfer;

/// Upstream: Isolation.test.ts "two models with the same definitions on one platform keep separate data"
#[test]
fn two_models_with_the_same_blocks_keep_separate_data() {
    let (billing, audit) = (Bank::new(None), Bank::new(None));
    billing.host.send(Register { id: "c-1".into(), name: "Sam".into() }).unwrap();
    billing.settle();
    audit.settle();
    let sam = Customer::at("c-1");
    assert_eq!(billing.host.state(&sam).unwrap(), CustomerState { name: "Sam".into() });
    assert_eq!(audit.host.state(&sam).unwrap(), CustomerState::default());
    let dashboard = billing.host.view(Dashboard, "c-1").unwrap();
    assert_eq!(dashboard.map(|dashboard| dashboard.name), Some("Sam".to_string()));
    assert_eq!(audit.host.view(Dashboard, "c-1").unwrap(), None::<CustomerDashboard>);
}

/// Upstream: Isolation.test.ts "two models running the same saga keep separate runs"
#[test]
fn two_models_running_the_same_saga_keep_separate_runs() {
    let (sales, support) = (accounts(100), accounts(100));
    sales.start(ExecuteTransfer, "t-1", input(40)).unwrap();
    support.start(ExecuteTransfer, "t-1", input(10)).unwrap();
    settle(&sales);
    settle(&support);
    assert_eq!(block_on(sales.result(ExecuteTransfer, "t-1")), Ok(()));
    assert_eq!(block_on(support.result(ExecuteTransfer, "t-1")), Ok(()));
    assert_eq!((balance(&sales, "alice"), balance(&sales, "bob")), (Int::from(60), Int::from(40)));
    assert_eq!(
        (balance(&support, "alice"), balance(&support, "bob")),
        (Int::from(90), Int::from(10))
    );
}

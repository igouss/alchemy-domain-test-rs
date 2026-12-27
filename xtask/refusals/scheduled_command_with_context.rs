//! A command that declares a request context scheduled without a caller.
use alchemy_domain_test::host::Host;
use alchemy_domain_test::story;
use bank_domain::{DepositMoney, bank};
use std::time::Duration;

#[story]
fn main() {
    let host = Host::builder(bank().unwrap()).build().unwrap();
    let _ = host.schedule(DepositMoney { account_id: "a-1", amount: 10 }, Duration::from_secs(1));
}

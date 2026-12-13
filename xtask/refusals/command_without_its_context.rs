//! A command sent by a story that carries nothing.
use alchemy_domain_test::{story, Story};
use bank_domain::DepositMoney;

#[story]
fn main() {
    let _ = Story::new().when(DepositMoney { account_id: "a-1", amount: 100 });
}

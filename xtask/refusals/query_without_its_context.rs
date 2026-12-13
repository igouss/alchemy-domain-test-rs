//! A query asked by a story that carries nothing.
use alchemy_domain_test::{story, Story};
use alchemy_domain_test::query::PageOptions;
use bank_domain::{AccountMovements, ForAccount, LedgerRow};

#[story]
fn main() {
    let rows = [] as [LedgerRow; 0];
    let _ = Story::new().query_rows(
        AccountMovements,
        ForAccount { account: "a-1" },
        PageOptions::new(),
        rows,
    );
}

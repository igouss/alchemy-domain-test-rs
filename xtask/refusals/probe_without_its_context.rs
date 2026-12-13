//! A check that asks a query a story that carries nothing does not carry the context of.
use alchemy_domain_test::{story, Story};
use alchemy_domain_test::query::PageOptions;
use bank_domain::{AccountMovements, ForAccount};

#[story]
fn main() {
    let _ = Story::new().holds("SeesItsMovements", async |probe| {
        let page = PageOptions::new();
        probe.query_page(AccountMovements, ForAccount { account: "a-1" }, page).await?;
        Ok(())
    });
}

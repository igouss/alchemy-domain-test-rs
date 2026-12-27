//! Queries through a host: a plain one, a paged one page by page, and a
//! caller the handler refuses (the bank's ledger queries).

use super::settle;
use alchemy_domain_test::host::{Caller, Host, HostError};
use alchemy_domain_test::query::{Page, PageOptions};
use alchemy_domain_test::story;
use bank_domain::*;

/// The bank Sam calls, with Sam's account and three deposits on it, settled.
#[story]
fn sams_ledger() -> Host {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 10 }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 20 }).unwrap();
    host.send(DepositMoney { account_id: "a-1", amount: 30 }).unwrap();
    settle(&host);
    host
}

#[story]
fn sams() -> ForAccount {
    ForAccount { account: "a-1" }
}

#[test]
#[story]
fn a_query_answers_from_what_the_projections_wrote() {
    let host = sams_ledger();
    let total = host.query(AccountTotal, sams()).unwrap();
    assert_eq!(total, Total { total: 60, movements: 3 });
}

#[test]
fn a_paged_query_answers_a_page_at_a_time() {
    let host = sams_ledger();
    let first = (host.query_page(AccountMovements, sams(), &PageOptions::new())).unwrap();
    let amounts = |page: &Page<LedgerRow>| -> Vec<Cents> {
        page.entries.iter().map(|row| row.amount).collect()
    };
    // Its default page size is 2.
    assert_eq!(amounts(&first), [Cents::new(10), Cents::new(20)]);
    let cursor = first.cursor.clone().expect("a next page");
    let next = PageOptions::new().after(cursor).take(5);
    let last = host.query_page(AccountMovements, sams(), &next).unwrap();
    assert_eq!(amounts(&last), [Cents::new(30)]);
    assert_eq!(last.cursor, None);
}

#[test]
#[story]
fn a_query_refuses_a_caller_its_handler_refuses() {
    let host = sams_ledger();
    let kim = Caller::new().provide(CurrentActor::Customer("kim"));
    let refused = host.query_with(AccountMovements, sams(), &PageOptions::new(), &kim);
    let Err(HostError::Rejected(rejection)) = refused else {
        panic!("expected the query's rejection, got {refused:?}");
    };
    assert_eq!(rejection, NotYourAccount { account: "a-1" });
}

#[test]
#[story]
fn query_as_and_query_page_as_take_a_caller_ergonomically() {
    let host = sams_ledger();
    let sam = Caller::new().provide(CurrentActor::Customer("sam"));
    let kim = Caller::new().provide(CurrentActor::Customer("kim"));

    let total = host.query_as(AccountTotal, sams(), &sam).unwrap();
    assert_eq!(total, Total { total: 60, movements: 3 });

    let refused_default_page = host.query_as(AccountMovements, sams(), &kim);
    let Err(HostError::Rejected(rejection)) = refused_default_page else {
        panic!("expected rejection, got {refused_default_page:?}");
    };
    assert_eq!(rejection, NotYourAccount { account: "a-1" });

    let page =
        host.query_page_as(AccountMovements, sams(), &PageOptions::new().take(1), &sam).unwrap();
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].amount, Cents::new(10));

    let refused_page =
        host.query_page_as(AccountMovements, sams(), &PageOptions::new().take(1), &kim);
    let Err(HostError::Rejected(rejection)) = refused_page else {
        panic!("expected rejection, got {refused_page:?}");
    };
    assert_eq!(rejection, NotYourAccount { account: "a-1" });
}

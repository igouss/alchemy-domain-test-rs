//! Queries through a host: a plain one, a paged one page by page, and a
//! caller the handler refuses (the bank's ledger queries).

use alchemy_domain_test::host::{Caller, Host, QueryError};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions};
use bank_domain::*;

/// The bank, with Sam's account and three deposits on it, settled.
fn sams_ledger() -> Host {
    let host = Host::builder(bank()).build().unwrap();
    host.send(OpenAccount {
        account_id: "a-1".into(),
        owner: "sam".into(),
        tax_id: Redacted::new("tax-sam".into()),
    })
    .unwrap();
    for amount in [10, 20, 30] {
        host.send(DepositMoney {
            account_id: "a-1".into(),
            amount: amount.into(),
        })
        .unwrap();
    }
    settle(&host);
    host
}

fn settle(host: &Host) {
    alchemy_domain_test::host::block_on(host.settle()).unwrap();
}

fn sams() -> ForAccount {
    ForAccount {
        account: "a-1".into(),
    }
}

#[test]
fn a_query_answers_from_what_the_projections_wrote() {
    let host = sams_ledger();
    let total = host.query::<AccountTotal>(sams()).unwrap();
    assert_eq!(
        total,
        Total {
            total: 60.into(),
            movements: 3
        }
    );
}

#[test]
fn a_paged_query_answers_a_page_at_a_time() {
    let host = sams_ledger();
    let first = (host.query_page::<AccountMovements>(sams(), &PageOptions::new())).unwrap();
    let amounts = |page: &Page<LedgerRow>| -> Vec<Int> {
        page.entries.iter().map(|row| row.amount).collect()
    };
    // Its default page size is 2.
    assert_eq!(amounts(&first), [Int::from(10), Int::from(20)]);
    let cursor = first.cursor.clone().expect("a next page");
    let next = PageOptions::new().after(cursor).take(5);
    let last = host.query_page::<AccountMovements>(sams(), &next).unwrap();
    assert_eq!(amounts(&last), [Int::from(30)]);
    assert_eq!(last.cursor, None);
}

#[test]
fn a_query_refuses_a_caller_its_handler_refuses() {
    let host = sams_ledger();
    let kim = Caller::new().provide(CurrentActor::Customer("kim".into()));
    let refused = host.query_with::<AccountMovements>(sams(), &PageOptions::new(), &kim);
    let Err(QueryError::Rejected(rejection)) = refused else {
        panic!("expected the query's rejection, got {refused:?}");
    };
    assert_eq!(
        rejection,
        NotYourAccount {
            account: "a-1".into()
        }
    );
}

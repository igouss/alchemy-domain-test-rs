//! Sagas through a host: Saga.test.ts's "starting a saga twice runs it
//! once, and its client reads the result", on the bank's `ExecuteTransfer`,
//! and a run that waits for a signal.

use alchemy_domain_test::host::{Host, SagaError, block_on};
use alchemy_domain_test::prelude::*;
use bank_domain::*;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;

/// Both futures, run together to their ends.
async fn both<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let (mut a, mut b) = (pin!(a), pin!(b));
    let (mut first, mut second) = (None, None);
    poll_fn(|cx| {
        if first.is_none()
            && let Poll::Ready(out) = a.as_mut().poll(cx)
        {
            first = Some(out);
        }
        if second.is_none()
            && let Poll::Ready(out) = b.as_mut().poll(cx)
        {
            second = Some(out);
        }
        match (first.take(), second.take()) {
            (Some(a), Some(b)) => Poll::Ready((a, b)),
            (a, b) => {
                (first, second) = (a, b);
                Poll::Pending
            }
        }
    })
    .await
}

/// The bank, with Alice's account holding `balance` and Bob's empty.
fn accounts(balance: i64) -> Host {
    let host = Host::builder(bank())
        .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
        .build()
        .unwrap();
    for (id, owner) in [("alice", "Alice"), ("bob", "Bob")] {
        host.send(OpenAccount {
            account_id: id.into(),
            owner: owner.into(),
            tax_id: Redacted::new(format!("tax-{id}").into()),
        })
        .unwrap();
    }
    host.send(DepositMoney {
        account_id: "alice".into(),
        amount: balance.into(),
    })
    .unwrap();
    host
}

fn input(amount: i64) -> TransferInput {
    TransferInput {
        from: "alice".into(),
        to: "bob".into(),
        amount: amount.into(),
    }
}

fn balance(host: &Host, id: &str) -> Int {
    host.state(&Account::at(id)).balance
}

#[test]
fn starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result() {
    let host = accounts(100);
    let first = host.start::<ExecuteTransfer>("t-9", input(40)).unwrap();
    let second = host.start::<ExecuteTransfer>("t-9", input(40)).unwrap();
    assert_eq!(second, first);
    // The result waits while the host settles.
    let (result, settled) = block_on(both(host.result::<ExecuteTransfer>("t-9"), host.settle()));
    settled.unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(balance(&host, "alice"), Int::from(60));
    assert_eq!(balance(&host, "bob"), Int::from(40));
}

#[test]
fn a_run_waits_for_its_signal_and_its_rejection_is_its_result() {
    let host = accounts(10_000);
    host.start::<ExecuteTransfer>("t-1", input(6000)).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(
        host.status::<ExecuteTransfer>("t-1").unwrap(),
        SagaStatus::Running
    );
    host.signal::<ExecuteTransfer, Approval>("t-1", false)
        .unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(
        block_on(host.result::<ExecuteTransfer>("t-1")),
        Err(SagaError::Rejected(TransferRefused::NotApproved))
    );
    assert_eq!(balance(&host, "alice"), Int::from(10_000));
}

#[test]
fn a_run_that_was_never_started_has_not_started() {
    let host = accounts(0);
    assert_eq!(
        host.status::<ExecuteTransfer>("t-0").unwrap(),
        SagaStatus::NotStarted
    );
}

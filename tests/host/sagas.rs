//! Sagas through a host: Saga.test.ts's "starting a saga twice runs it
//! once, and its client reads the result", on the bank's `ExecuteTransfer`,
//! and a run that waits for a signal.

use alchemy_domain_test::host::{Caller, Host, SagaError, SendOptions, block_on};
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

/// The bank, with Alice's account holding `balance` and Bob's empty, each
/// opened by its owner.
#[story]
fn accounts(balance: u32) -> Host {
    let host = Host::builder(bank())
        .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) })
        .build()
        .unwrap();
    for (id, owner) in [("alice", "Alice"), ("bob", "Bob")] {
        let open = OpenAccount {
            account_id: id.into(),
            owner: owner.into(),
            tax_id: Redacted::new(format!("tax-{id}").into()),
        };
        let by_owner = Caller::new().provide(CurrentActor::Customer(id.into()));
        host.send_with(open, SendOptions::default().by(by_owner)).unwrap();
    }
    host.send(DepositMoney { account_id: "alice", amount: Cents::new(balance) }).unwrap();
    host
}

/// Alice's transfer to Bob, waiting for an approval over the threshold.
#[story]
fn input(amount: u32) -> TransferInput {
    TransferInput {
        from: "alice",
        to: "bob",
        amount: Cents::new(amount),
        requested_by: CurrentActor::Customer("alice"),
        needs_approval: Cents::new(amount) > APPROVAL_THRESHOLD,
    }
}

fn balance(host: &Host, id: &str) -> Int {
    host.state(&Account::at(id)).balance()
}

/// Upstream: Saga.test.ts "starting a saga twice runs it once, and its client reads the result"
#[test]
fn starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result() {
    let host = accounts(100);
    let first = host.start(ExecuteTransfer, "t-9", input(40)).unwrap();
    let second = host.start(ExecuteTransfer, "t-9", input(40)).unwrap();
    assert_eq!(second, first);
    // The result waits while the host settles.
    let (result, settled) = block_on(both(host.result(ExecuteTransfer, "t-9"), host.settle()));
    settled.unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(balance(&host, "alice"), Int::from(60));
    assert_eq!(balance(&host, "bob"), Int::from(40));
}

#[test]
fn a_run_waits_for_its_signal_and_its_rejection_is_its_result() {
    let host = accounts(10_000);
    host.start(ExecuteTransfer, "t-1", input(20_000)).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(ExecuteTransfer, "t-1").unwrap(), SagaStatus::Running);
    host.signal(ExecuteTransfer, "t-1", Approval, ApprovalOutcome::Approved).unwrap();
    block_on(host.settle()).unwrap();
    let short =
        DebitRejection::InsufficientFunds { balance: 10_000.into(), requested: Cents::new(20_000) };
    assert_eq!(
        block_on(host.result(ExecuteTransfer, "t-1")),
        Err(SagaError::Rejected(TransferRefused::Debit(short)))
    );
    assert_eq!(balance(&host, "alice"), Int::from(10_000));
}

#[test]
fn a_run_that_was_never_started_has_not_started() {
    let host = accounts(0);
    assert_eq!(host.status(ExecuteTransfer, "t-0").unwrap(), SagaStatus::NotStarted);
}

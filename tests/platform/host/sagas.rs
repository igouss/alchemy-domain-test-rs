//! Sagas through a host (Saga.test.ts): started twice a saga runs once and its client reads the
//! result; a run waits for its signal; a run never started has not started.

use alchemy_domain_test::effects::join;
use alchemy_domain_test::host::{Caller, Host, SagaError, SendOptions, block_on};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// The bank, with Alice's account holding `balance` and Bob's empty, each
/// opened by its owner.
#[story]
fn accounts(balance: u32) -> Host {
    let host = Host::builder(bank().unwrap())
        .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) })
        .provide(CurrentActor::System("bank"))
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
    let (result, settled) = block_on(join(host.result(ExecuteTransfer, "t-9"), host.settle()));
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

#[test]
fn a_saga_run_is_neither_restarted_nor_told_when_the_event_its_command_recorded_is_rewritten() {
    let host = accounts(100);
    host.start(ExecuteTransfer, "t-9", input(40)).unwrap();
    block_on(host.settle()).unwrap();
    let status = host.status(ExecuteTransfer, "t-9").unwrap();
    let (alice, bob) = (Account::at("alice"), Account::at("bob"));
    let recorded = host.events(&alice).len();

    host.rewrite(&bob, DeleteAccount).unwrap();
    block_on(host.settle()).unwrap();

    assert_eq!(host.events(&bob), Vec::new());
    assert_eq!(host.status(ExecuteTransfer, "t-9").unwrap(), status);
    assert_eq!(host.events(&alice).len(), recorded);
    assert_eq!(host.failures(), Vec::new());
}

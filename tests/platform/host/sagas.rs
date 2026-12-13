//! Sagas through a host (Saga.test.ts): started twice a saga runs once and its client reads the
//! result; a run waits for its signal; a run never started has not started; a waiting run keeps
//! its input when the event that started it is rewritten.

use alchemy_domain_test::effects::join;
use alchemy_domain_test::host::{Caller, Host, HostError, SendOptions, block_on};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::{
    Aggregate, Block, Envelope, Int, Message, Model, Redacted, story, variants,
};
use bank_domain::*;

/// The bank, with Alice's account holding `balance` and Bob's empty, each
/// opened by its owner.
#[story]
pub(super) fn accounts(balance: u32) -> Host {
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
pub(super) fn input(amount: u32) -> TransferInput {
    TransferInput {
        from: "alice",
        to: "bob",
        amount: Cents::new(amount),
        requested_by: CurrentActor::Customer("alice"),
        needs_approval: Cents::new(amount) > APPROVAL_THRESHOLD,
    }
}

pub(super) fn balance(host: &Host, id: &str) -> Int {
    host.state(&Account::at(id)).unwrap().balance()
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
    result.unwrap();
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
    let Err(HostError::Rejected(refused)) = block_on(host.result(ExecuteTransfer, "t-1")) else {
        panic!("the run ends with its rejection");
    };
    assert_eq!(refused, TransferRefused::Debit(short));
    assert_eq!(balance(&host, "alice"), Int::from(10_000));
}

#[test]
fn a_run_that_was_never_started_has_not_started() {
    let host = accounts(0);
    assert_eq!(host.status(ExecuteTransfer, "t-0").unwrap(), SagaStatus::NotStarted);
}

/// Restates the amount a transfer request asks to move.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct RestateAmount {
    amount: Cents,
}
impl Rewrite for RestateAmount {
    type Aggregate = Transfer;
    const CHANGES: Variants<TransferEvent> = variants![TransferEvent::Requested];
    fn event(&self, event: &TransferEvent, _: &Envelope<'_>) -> Option<TransferEvent> {
        Some(match event.clone() {
            TransferEvent::Requested { from, to, requested_by, needs_approval, .. } => {
                let amount = self.amount;
                TransferEvent::Requested { from, to, amount, requested_by, needs_approval }
            }
            other => other,
        })
    }
}

/// The bank's accounts and transfers, whose requests `RestateAmount` may restate; Alice's
/// account holds 20 000 and Bob's is empty.
#[story]
fn restatable_transfers() -> Host {
    let model = Model::builder("Transfers")
        .aggregate(Account)
        .aggregate(Transfer)
        .policy(|_| TransferExecution)
        .saga(ExecuteTransfer, |_| ExecuteTransfer)
        .rewrite::<RestateAmount>()
        .build()
        .unwrap();
    let host = Host::builder(model).provide(CurrentActor::System("bank")).build().unwrap();
    for (id, owner) in [("alice", "Alice"), ("bob", "Bob")] {
        let open = OpenAccount {
            account_id: id.into(),
            owner: owner.into(),
            tax_id: Redacted::new(format!("tax-{id}").into()),
        };
        let by_owner = Caller::new().provide(CurrentActor::Customer(id.into()));
        host.send_with(open, SendOptions::default().by(by_owner)).unwrap();
    }
    for _ in 0..2 {
        host.send(DepositMoney { account_id: "alice", amount: 10_000 }).unwrap();
    }
    host
}

/// A run waiting for approval keeps the input it started with when the request that started
/// it is restated to 4 000: run again from the restated request, or told of it, it would move
/// 4 000, not 12 000.
#[test]
fn a_waiting_saga_run_is_neither_restarted_nor_told_when_the_event_that_started_it_is_rewritten() {
    let host = restatable_transfers();
    let request = RequestTransfer {
        transfer_id: "t-1".into(),
        from: "alice".into(),
        to: "bob".into(),
        amount: Cents::new(12_000),
    };
    host.send(request).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(ExecuteTransfer, "t-1").unwrap(), SagaStatus::Running);

    let transfer = Transfer::at("t-1");
    host.rewrite(&transfer, RestateAmount { amount: Cents::new(4_000) }).unwrap();
    block_on(host.settle()).unwrap();
    let restated = TransferEvent::Requested {
        from: "alice".into(),
        to: "bob".into(),
        amount: Cents::new(4_000),
        requested_by: CurrentActor::System("bank".into()),
        needs_approval: true,
    };
    let events: Vec<TransferEvent> =
        host.events(&transfer).unwrap().into_iter().map(|e| e.event).collect();
    assert_eq!(events, vec![restated]);
    assert_eq!(host.status(ExecuteTransfer, "t-1").unwrap(), SagaStatus::Running);

    host.signal(ExecuteTransfer, "t-1", Approval, ApprovalOutcome::Approved).unwrap();
    let (result, settled) = block_on(join(host.result(ExecuteTransfer, "t-1"), host.settle()));
    settled.unwrap();
    result.unwrap();
    assert_eq!(balance(&host, "alice"), Int::from(8_000));
    assert_eq!(balance(&host, "bob"), Int::from(12_000));
    assert_eq!(host.failures(), Vec::new());
}

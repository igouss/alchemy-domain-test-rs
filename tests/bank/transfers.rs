//! Transfers (upstream's Bank.story.test.ts): money moves only from the sender's own account, is
//! refunded when the destination can't take it, and a large transfer waits for an agent's approval.

use super::{in_memory, opened};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn requested(amount: u32, requested_by: CurrentActor, needs_approval: bool) -> TransferEvent {
    TransferEvent::TransferRequested {
        from: "a-1".into(),
        to: "a-2".into(),
        amount: Cents::new(amount),
        requested_by,
        needs_approval,
    }
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer debits the source, credits the destination and completes"
#[test]
#[story]
fn a_transfer_debits_the_source_credits_the_destination_and_completes() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(
            &t1,
            [requested(40, CurrentActor::Customer("c-1"), false), TransferEvent::TransferCompleted],
        )
        .then(
            &a1,
            [AccountEvent::TransferDebited { transfer_id: "t-1", amount: 40, balance_after: 60 }],
        )
        .then(
            &a2,
            [AccountEvent::TransferCredited { transfer_id: "t-1", amount: 40, balance_after: 40 }],
        )
        .view_is(TransferStatus, "t-1", |progress| {
            progress.legs.debited
                && progress.legs.credited
                && progress.status() == Status::Completed
        })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a transfer completes: the process manager drives both accounts"
#[test]
#[story]
fn a_transfer_completes_the_process_manager_drives_both_accounts() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    let moved =
        |direction| TransferMoved { transfer_id: "t-1".into(), amount: Cents::new(40), direction };
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(&t1, [requested(40, CurrentActor::Customer("c-1"), false)])
        .then(
            &a1,
            [AccountEvent::TransferDebited { transfer_id: "t-1", amount: 40, balance_after: 60 }],
        )
        .then(
            &a2,
            [AccountEvent::TransferCredited { transfer_id: "t-1", amount: 40, balance_after: 40 }],
        )
        .then(&t1, [TransferEvent::TransferCompleted])
        .view_is(TransferStatus, "t-1", |progress| progress.status() == Status::Completed)
        .emitted(AccountTransfers, "a-1", [moved(Direction::Out)])
        .emitted(AccountTransfers, "a-2", [moved(Direction::In)])
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer from someone else's account fails without moving money"
#[test]
#[story]
fn a_transfer_from_someone_elses_account_fails_without_moving_money() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-2"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(
            &t1,
            [
                requested(40, CurrentActor::Customer("c-2"), false),
                TransferEvent::TransferFailed { reason: "not your account" },
            ],
        )
        .view_is(AccountSummary, "a-1", |summary| summary.balance == 100)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a customer can't move money out of someone else's account with a transfer"
#[test]
#[story]
fn a_customer_cant_move_money_out_of_someone_elses_account_with_a_transfer() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-2"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(&t1, [requested(40, CurrentActor::Customer("c-2"), false)])
        .then_nothing(&a1)
        .then(&t1, [TransferEvent::TransferFailed { reason: "not your account" }])
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer to an unopened account is refunded"
#[test]
#[story]
fn a_transfer_to_an_unopened_account_is_refunded() {
    let (a1, t1) = (Account::at("a-1"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(
            &a1,
            [
                AccountEvent::TransferDebited { transfer_id: "t-1", amount: 40, balance_after: 60 },
                AccountEvent::TransferRefunded {
                    transfer_id: "t-1",
                    amount: 40,
                    balance_after: 100,
                },
            ],
        )
        .then(
            &t1,
            [
                requested(40, CurrentActor::Customer("c-1"), false),
                TransferEvent::TransferFailed { reason: "destination account not open" },
            ],
        )
        .view_is(TransferStatus, "t-1", |progress| {
            progress.legs.refunded
                && progress.failed_reason == Some(Str::new("destination account not open"))
        })
        .check_on(&in_memory());
}

/// Upstream: cluster-domain Bank.story.test.ts "a transfer to the same account is rejected"
#[test]
#[story]
fn a_transfer_to_the_same_account_is_rejected() {
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-1", amount: 40 })
        .rejected(RequestRejection::SameAccount)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a large transfer waits for a support agent's approval"
#[test]
#[story]
fn a_large_transfer_waits_for_a_support_agents_approval() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [
                opened("c-1"),
                AccountEvent::MoneyDeposited { amount: 100_000, balance_after: 100_000 },
            ],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 20_000 })
        .then(&t1, [requested(20_000, CurrentActor::Customer("c-1"), true)])
        .then_nothing(&a1)
        .view_is(TransferStatus, "t-1", |progress| progress.status() == Status::AwaitingApproval)
        .provide(CurrentActor::Agent("support-7"))
        .when(ApproveTransfer { transfer_id: "t-1" })
        .then(
            &t1,
            [
                TransferEvent::TransferApproved {
                    from: "a-1",
                    to: "a-2",
                    amount: 20_000,
                    requested_by: CurrentActor::Customer("c-1"),
                    approved_by: CurrentActor::Agent("support-7"),
                },
                TransferEvent::TransferCompleted,
            ],
        )
        .then(
            &a1,
            [AccountEvent::TransferDebited {
                transfer_id: "t-1",
                amount: 20_000,
                balance_after: 80_000,
            }],
        )
        .then(
            &a2,
            [AccountEvent::TransferCredited {
                transfer_id: "t-1",
                amount: 20_000,
                balance_after: 20_000,
            }],
        )
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "an unapproved transfer expires when its approval window closes"
#[test]
#[story]
fn an_unapproved_transfer_expires_when_its_approval_window_closes() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .clock("2026-01-01T09:00:00Z")
        .given(
            &a1,
            [
                opened("c-1"),
                AccountEvent::MoneyDeposited { amount: 100_000, balance_after: 100_000 },
            ],
        )
        .given(&a2, [opened("c-2")])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 20_000 })
        .then(&t1, [requested(20_000, CurrentActor::Customer("c-1"), true)])
        .clock("2026-01-02T08:59:00Z")
        .then_nothing(&t1)
        .clock("2026-01-02T09:00:00Z")
        .then(&t1, [TransferEvent::TransferFailed { reason: "not approved in time" }])
        // Approval and expiry race on the Transfer; expiry won, so approval is too late.
        .provide(CurrentActor::Agent("support-7"))
        .when(ApproveTransfer { transfer_id: "t-1" })
        .rejected(ApproveRejection::NotAwaitingApproval)
        .then_nothing(&a1)
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a transfer to a closed account is compensated"
#[test]
#[story]
fn a_transfer_to_a_closed_account_is_compensated() {
    let (a1, a2, t1) = (Account::at("a-1"), Account::at("a-2"), Transfer::at("t-1"));
    Story::new()
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .given(&a2, [opened("c-2"), AccountEvent::AccountClosed])
        .provide(CurrentActor::Customer("c-1"))
        .when(RequestTransfer { transfer_id: "t-1", from: "a-1", to: "a-2", amount: 40 })
        .then(&t1, [requested(40, CurrentActor::Customer("c-1"), false)])
        .then(
            &a1,
            [
                AccountEvent::TransferDebited { transfer_id: "t-1", amount: 40, balance_after: 60 },
                AccountEvent::TransferRefunded {
                    transfer_id: "t-1",
                    amount: 40,
                    balance_after: 100,
                },
            ],
        )
        .then(&t1, [TransferEvent::TransferFailed { reason: "destination account not open" }])
        .view_is(TransferStatus, "t-1", |progress| {
            progress.amount == Some(Cents::new(40))
                && progress.legs.debited
                && !progress.legs.credited
                && progress.legs.refunded
        })
        .check_on(&in_memory());
}

#[test]
#[story]
fn a_saga_is_started_from_outside_the_model() {
    let (a1, a2) = (Account::at("a-1"), Account::at("a-2"));
    Story::new()
        .given(&a1, [opened("c-1"), AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
        .given(&a2, [opened("c-2")])
        .start(
            ExecuteTransfer,
            "t-9",
            TransferInput {
                from: "a-1",
                to: "a-2",
                amount: 20,
                requested_by: CurrentActor::Customer("c-1"),
                needs_approval: false,
            },
        )
        .then(
            &a1,
            [AccountEvent::TransferDebited { transfer_id: "t-9", amount: 20, balance_after: 30 }],
        )
        .then(
            &a2,
            [AccountEvent::TransferCredited { transfer_id: "t-9", amount: 20, balance_after: 20 }],
        )
        .then_nothing(&Transfer::at("t-9"))
        .saga(ExecuteTransfer, "t-9", SagaStatus::Completed(()))
        .saga(ExecuteTransfer, "t-1", SagaStatus::NotStarted)
        .check_on(&in_memory());
}

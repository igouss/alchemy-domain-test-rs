//! A policy starts a transfer saga: a failed step undoes the ones before it, and a transfer
//! that needs approval waits for it, until the wait times out on the story's clock.

use super::model::*;
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::{Story, story};

/// Upstream: Saga.test.ts "a policy starts a saga that debits and credits"
#[test]
#[story]
fn a_policy_starts_a_saga_that_debits_and_credits() {
    Story::new()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40)])
        .then(&bob(), [credited(40)])
        .saga(MoveMoney, "t-1", SagaStatus::Completed(Moved { approved_by: None }))
        .check_on(&transfers(MoveMoney));
}

/// Upstream: Saga.test.ts "a failed step undoes the steps before it"
#[test]
#[story]
fn a_failed_step_undoes_the_steps_before_it() {
    Story::new()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }, WalletEvent::Closed])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then(&alice(), [debited(40), refunded(40)])
        .then_nothing(&bob())
        .saga(MoveMoney, "t-1", SagaStatus::Rejected(MoveRefused::DestinationClosed))
        .check_on(&transfers(MoveMoney));
}

/// Upstream: Saga.test.ts "a refused first step rejects the saga"
#[test]
#[story]
fn a_refused_first_step_rejects_the_saga() {
    Story::new()
        .given(&alice(), [WalletEvent::Opened { balance: 10 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request(40))
        .then(&t1(), [requested(40)])
        .then_nothing(&alice())
        .saga(MoveMoney, "t-1", SagaStatus::Rejected(MoveRefused::Insufficient { balance: 10 }))
        .check_on(&transfers(MoveMoney));
}

/// Upstream: Saga.test.ts "waits for a signal before it runs"
#[test]
#[story]
fn waits_for_a_signal_before_it_runs() {
    Story::new()
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request_with_approval(40))
        .then(&t1(), [requested_with_approval(40)])
        .then_nothing(&alice())
        .saga(MoveMoney, "t-1", SagaStatus::Running)
        .signal(MoveMoney, "t-1", Approval, "agent-7")
        .then(&alice(), [debited(40)])
        .then(&bob(), [credited(40)])
        .saga(MoveMoney, "t-1", SagaStatus::Completed(Moved { approved_by: Some("agent-7") }))
        .check_on(&transfers(MoveMoney));
}

/// Upstream: Saga.test.ts "rejects when the wait times out on the story's clock"
#[test]
#[story]
fn rejects_when_the_wait_times_out_on_the_story_s_clock() {
    Story::new()
        .clock("2026-01-01T09:00:00Z")
        .given(&alice(), [WalletEvent::Opened { balance: 100 }])
        .given(&bob(), [WalletEvent::Opened { balance: 0 }])
        .when(request_with_approval(40))
        .then(&t1(), [requested_with_approval(40)])
        .clock("2026-01-02T08:59:00Z")
        .saga(MoveMoney, "t-1", SagaStatus::Running)
        .clock("2026-01-02T09:00:00Z")
        .saga(MoveMoney, "t-1", SagaStatus::Rejected(MoveRefused::NotApproved))
        .then_nothing(&alice())
        .check_on(&transfers(MoveMoney));
}

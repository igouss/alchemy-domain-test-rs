use super::{ApproveTransfer, CompleteTransfer, ExpireTransfer, FailTransfer, RequestTransfer};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TransferEvent {
    TransferRequested {
        from: Str,
        to: Str,
        amount: Cents,
        requested_by: CurrentActor,
        /// At or above [`APPROVAL_THRESHOLD`](super::APPROVAL_THRESHOLD): it waits for `ApproveTransfer`.
        needs_approval: bool,
    },
    TransferApproved {
        from: Str,
        to: Str,
        amount: Cents,
        requested_by: CurrentActor,
        approved_by: CurrentActor,
    },
    TransferCompleted,
    TransferFailed {
        reason: Str,
    },
}

/// What a transfer moves, and for whom.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Details {
    pub from: Str,
    pub to: Str,
    pub amount: Cents,
    pub requested_by: CurrentActor,
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum TransferState {
    #[default]
    New,
    AwaitingApproval(Details),
    Pending(Details),
    Completed,
    Failed {
        reason: Str,
    },
}

/// A transfer between two accounts: the state of the `ExecuteTransfer` run
/// that carries it out. Large transfers wait for approval until their
/// window closes; approval and expiry race on this one instance, so one of
/// them wins.
#[derive(Debug)]
pub struct Transfer;

impl Aggregate for Transfer {
    const NAME: &'static str = "Transfer";
    type State = TransferState;
    type Event = TransferEvent;
    type Commands =
        (RequestTransfer, ApproveTransfer, ExpireTransfer, CompleteTransfer, FailTransfer);
    fn evolve(_: TransferState, event: &TransferEvent, _: &Envelope<'_>) -> TransferState {
        match event {
            TransferEvent::TransferRequested { from, to, amount, requested_by, needs_approval } => {
                let details = Details {
                    from: from.clone(),
                    to: to.clone(),
                    amount: *amount,
                    requested_by: requested_by.clone(),
                };
                if *needs_approval {
                    TransferState::AwaitingApproval(details)
                } else {
                    TransferState::Pending(details)
                }
            }
            TransferEvent::TransferApproved { from, to, amount, requested_by, .. } => {
                TransferState::Pending(Details {
                    from: from.clone(),
                    to: to.clone(),
                    amount: *amount,
                    requested_by: requested_by.clone(),
                })
            }
            TransferEvent::TransferCompleted => TransferState::Completed,
            TransferEvent::TransferFailed { reason } => {
                TransferState::Failed { reason: reason.clone() }
            }
        }
    }
}

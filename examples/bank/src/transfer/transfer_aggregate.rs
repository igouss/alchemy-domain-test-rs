use super::{ApproveTransfer, CompleteTransfer, ExpireTransfer, FailTransfer, RequestTransfer};
use crate::Cents;
use crate::CurrentActor;
use alchemy_domain_test::{Aggregate, Block, Envelope, Message, Str, Symbolic};

/// What happened to a transfer.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum TransferEvent {
    /// Someone asked to move money between two accounts.
    #[message(tag = "TransferRequested")]
    Requested {
        /// The source account, by id.
        from: Str,
        /// The destination account, by id.
        to: Str,
        /// How much to move, in cents.
        amount: Cents,
        /// Who asked: a customer may only move money out of an account they own.
        requested_by: CurrentActor,
        /// At or above [`APPROVAL_THRESHOLD`](super::APPROVAL_THRESHOLD): it waits for `ApproveTransfer`.
        needs_approval: bool,
    },
    /// A support agent approved a large transfer in time. It carries the request on, so the run
    /// has what it moves.
    #[message(tag = "TransferApproved")]
    Approved {
        /// The source account, by id, as requested.
        from: Str,
        /// The destination account, by id, as requested.
        to: Str,
        /// How much to move, in cents, as requested.
        amount: Cents,
        /// Who requested the transfer.
        requested_by: CurrentActor,
        /// The agent who approved it.
        approved_by: CurrentActor,
    },
    /// The money arrived in the destination account.
    #[message(tag = "TransferCompleted")]
    Completed,
    /// The money could not move, or the approval window closed first.
    #[message(tag = "TransferFailed")]
    Failed {
        /// Why: `TransferRefused::reason`'s words, or `not approved in time`.
        reason: Str,
    },
}

/// What a transfer moves, and for whom.
#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct Details {
    /// The account the money leaves, by id.
    pub from: Str,
    /// The account the money goes to, by id.
    pub to: Str,
    /// How much moves, in cents.
    pub amount: Cents,
    /// Who requested the transfer.
    pub requested_by: CurrentActor,
}

/// Where a transfer is in its life.
#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum TransferState {
    /// Not requested yet: the state of every transfer id at first.
    #[default]
    New,
    /// A large transfer, waiting for an agent's approval until its window closes.
    AwaitingApproval(Details),
    /// Approved, or small enough to need no approval: the money is moving.
    Pending(Details),
    /// The money arrived.
    Completed,
    /// The money did not move, or no agent approved it in time.
    Failed {
        /// Why, as `TransferEvent::Failed` recorded it.
        reason: Str,
    },
}

/// A transfer between two accounts: the state of the `ExecuteTransfer` run
/// that carries it out. Large transfers wait for approval until their
/// window closes; approval and expiry race on this one instance, so one of
/// them wins.
#[derive(Debug, Block)]
pub struct Transfer;

impl Aggregate for Transfer {
    type State = TransferState;
    type Event = TransferEvent;
    type Commands =
        (RequestTransfer, ApproveTransfer, ExpireTransfer, CompleteTransfer, FailTransfer);
    fn evolve(_: TransferState, event: &TransferEvent, _: &Envelope<'_>) -> TransferState {
        match event {
            TransferEvent::Requested { from, to, amount, requested_by, needs_approval } => {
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
            TransferEvent::Approved { from, to, amount, requested_by, .. } => {
                TransferState::Pending(Details {
                    from: from.clone(),
                    to: to.clone(),
                    amount: *amount,
                    requested_by: requested_by.clone(),
                })
            }
            TransferEvent::Completed => TransferState::Completed,
            TransferEvent::Failed { reason } => TransferState::Failed { reason: reason.clone() },
        }
    }
}

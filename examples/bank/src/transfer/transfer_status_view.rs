use super::{Transfer, TransferEvent};
use crate::Cents;
use crate::CurrentActor;
use crate::account::{Account, AccountEvent, NotOwner};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{Fold, Folds, Message, Timestamp, View};

/// Where one transfer is, assembled from the Transfer and both accounts.
/// Each event sets its own fact, so the order they arrive in does not matter.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Progress {
    /// The source account, by id; `None` until the request is folded.
    pub from: Option<String>,
    /// The destination account, by id; `None` until the request is folded.
    pub to: Option<String>,
    /// How much the transfer moves, in cents; `None` until the request is folded.
    pub amount: Option<Cents>,
    /// Who requested the transfer: the one customer, besides agents, who may read its progress.
    pub requested_by: Option<CurrentActor>,
    /// Whether it waits for an agent's approval now.
    pub awaiting_approval: bool,
    /// Which movements of its money the accounts have recorded.
    pub legs: Legs,
    /// When it completed: the time `TransferCompleted` was recorded.
    pub completed_at: Option<Timestamp>,
    /// Why it failed, if it did.
    pub failed_reason: Option<String>,
}

/// Which movements of a transfer's money the accounts have recorded.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Legs {
    /// The source account took the money out.
    pub debited: bool,
    /// The destination account paid the money in.
    pub credited: bool,
    /// The source account was paid back, after the credit failed.
    pub refunded: bool,
}

/// Where a transfer is, in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Requested, needing no approval or approved, and not yet debited.
    Pending,
    /// Waiting for an agent's approval.
    AwaitingApproval,
    /// Debited from the source, and neither completed nor failed yet.
    InFlight,
    /// The money arrived.
    Completed,
    /// The money did not move, or no agent approved it in time.
    Failed,
}

impl Progress {
    /// Where the transfer is: its outcome once it has one, else in flight once debited, else
    /// waiting for approval or pending.
    #[must_use]
    pub fn status(&self) -> Status {
        if self.completed_at.is_some() {
            Status::Completed
        } else if self.failed_reason.is_some() {
            Status::Failed
        } else if self.legs.debited {
            Status::InFlight
        } else if self.awaiting_approval {
            Status::AwaitingApproval
        } else {
            Status::Pending
        }
    }
}

/// The progress of each transfer, keyed by the transfer. Its requester and
/// agents read it; a recipient sees the transfer in `AccountTransfers`.
#[derive(Debug, View)]
#[view(state = Progress, sources(Transfer, Account), context = CurrentActor, rejection = NotOwner)]
pub struct TransferStatus;

impl Folds<Transfer> for TransferStatus {
    fn fold(mut progress: Progress, fold: &Fold<'_, Transfer>) -> Progress {
        match fold.event {
            TransferEvent::Requested { from, to, amount, requested_by, needs_approval } => {
                progress.from = Some(from.clone());
                progress.to = Some(to.clone());
                progress.amount = Some(*amount);
                progress.requested_by = Some(requested_by.clone());
                progress.awaiting_approval = *needs_approval;
            }
            TransferEvent::Approved { .. } => progress.awaiting_approval = false,
            TransferEvent::Completed => progress.completed_at = Some(fold.envelope.at()),
            TransferEvent::Failed { reason } => {
                progress.awaiting_approval = false;
                progress.failed_reason = Some(reason.clone());
            }
        }
        progress
    }
}

impl Folds<Account> for TransferStatus {
    fn keys(_: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
        match event {
            AccountEvent::TransferDebited { transfer_id, .. }
            | AccountEvent::TransferCredited { transfer_id, .. }
            | AccountEvent::TransferRefunded { transfer_id, .. } => vec![To::key(transfer_id)],
            _ => vec![],
        }
    }

    fn fold(mut progress: Progress, fold: &Fold<'_, Account>) -> Progress {
        match fold.event {
            AccountEvent::TransferDebited { .. } => progress.legs.debited = true,
            AccountEvent::TransferCredited { .. } => progress.legs.credited = true,
            AccountEvent::TransferRefunded { .. } => progress.legs.refunded = true,
            _ => {}
        }
        progress
    }
}

/// Nothing to protect until the transfer is folded; agents read any.
impl Validates<TransferStatus> for TransferStatus {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        progress: Option<&Progress>,
    ) -> Result<(), NotOwner> {
        match (read.context(), progress.and_then(|progress| progress.requested_by.as_ref())) {
            (CurrentActor::Agent(_), _) | (_, None) => Ok(()),
            (CurrentActor::Customer(reader), Some(CurrentActor::Customer(requester)))
                if reader == requester =>
            {
                Ok(())
            }
            _ => Err(NotOwner),
        }
    }
}

use super::{Transfer, TransferEvent};
use crate::Cents;
use crate::CurrentActor;
use crate::account::{Account, AccountEvent, NotOwner};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::read::{ReadRequest, ValidatesView};

/// Where one transfer is, assembled from the Transfer and both accounts.
/// Each event sets its own fact, so the order they arrive in does not matter.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Progress {
    pub from: Option<Str>,
    pub to: Option<Str>,
    pub amount: Option<Cents>,
    pub requested_by: Option<CurrentActor>,
    pub awaiting_approval: bool,
    pub legs: Legs,
    pub completed_at: Option<Timestamp>,
    pub failed_reason: Option<Str>,
}

/// Which movements of a transfer's money the accounts have recorded.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Legs {
    pub debited: bool,
    pub credited: bool,
    pub refunded: bool,
}

/// Where a transfer is, in a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    AwaitingApproval,
    InFlight,
    Completed,
    Failed,
}

impl Progress {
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
#[derive(Debug)]
pub struct TransferStatus;

impl View for TransferStatus {
    const NAME: &'static str = "TransferStatus";
    type State = Progress;
    type Event = Never;
    type Context = CurrentActor;
    type Rejection = NotOwner;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Transfer>().from::<Account>();
    }
}

impl Folds<Transfer> for TransferStatus {
    fn fold(mut progress: Progress, fold: &Fold<'_, Transfer>) -> Progress {
        match fold.event {
            TransferEvent::TransferRequested { from, to, amount, requested_by, needs_approval } => {
                progress.from = Some(from.clone());
                progress.to = Some(to.clone());
                progress.amount = Some(*amount);
                progress.requested_by = Some(requested_by.clone());
                progress.awaiting_approval = *needs_approval;
            }
            TransferEvent::TransferApproved { .. } => progress.awaiting_approval = false,
            TransferEvent::TransferCompleted => progress.completed_at = Some(fold.envelope.at()),
            TransferEvent::TransferFailed { reason } => {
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
impl ValidatesView<TransferStatus> for TransferStatus {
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

use super::{Transfer, TransferEvent};
use crate::{Account, Cents, CurrentActor, NotOwner, OwnedBy, must_own};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{Fold, Folds, Message, Str, View};

/// Which way a transfer moved money, seen from one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum Direction {
    /// Into the account: it is the transfer's destination.
    In,
    /// Out of the account: it is the transfer's source.
    Out,
}

/// Money moved in or out of an account by a transfer.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct TransferMoved {
    /// The transfer that moves the money.
    pub transfer_id: Str,
    /// How much the transfer moves, in cents.
    pub amount: Cents,
    /// Whether the money comes into the account or leaves it.
    pub direction: Direction,
}

/// The transfers touching each account: a request reaches the source
/// through the `out` route and the destination through `in`, so the
/// recipient sees its incoming transfers too. It keeps the account's owner,
/// who reads it, as agents do.
#[derive(Debug, View)]
#[view(
    state = OwnedBy,
    event = TransferMoved,
    sources(Transfer, Account),
    context = CurrentActor,
    rejection = NotOwner,
)]
pub struct AccountTransfers;

impl Folds<Transfer> for AccountTransfers {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::Requested { from, to, .. } => {
                vec![To::route("out", from), To::route("in", to)]
            }
            _ => vec![],
        }
    }

    fn emit(fold: &Fold<'_, Transfer>, _: &OwnedBy, _: &OwnedBy) -> Vec<TransferMoved> {
        let TransferEvent::Requested { amount, .. } = fold.event else {
            return vec![];
        };
        let direction = if fold.route == Some("out") { Direction::Out } else { Direction::In };
        vec![TransferMoved { transfer_id: fold.source.id().into(), amount: *amount, direction }]
    }
}

impl Folds<Account> for AccountTransfers {
    fn fold(owner: OwnedBy, fold: &Fold<'_, Account>) -> OwnedBy {
        owner.after(fold.event)
    }
}

impl Validates<AccountTransfers> for AccountTransfers {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        owner: Option<&OwnedBy>,
    ) -> Result<(), NotOwner> {
        must_own(read.context(), owner.and_then(|owner| owner.customer_id.as_ref()))
    }
}

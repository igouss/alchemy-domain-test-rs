use super::{Transfer, TransferEvent};
use crate::Cents;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::view::To;
use alchemy_domain_test::{Fold, Folds, Int, Message, View};

/// What `TransferParties` emits to each party of a requested transfer.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum PartyEvent {
    /// The account is the sender of a requested transfer.
    PaysOut {
        /// How much it is asked to pay out, in cents.
        amount: Cents,
    },
    /// The account is the receiver of a requested transfer.
    PaidIn {
        /// How much it is to receive, in cents.
        amount: Cents,
    },
}

/// What an account was asked to pay out and to receive, over every transfer requested.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct PartyTotals {
    /// The total of the requested transfers it sends, in cents.
    pub out: Int,
    /// The total of the requested transfers it receives, in cents.
    pub r#in: Int,
}

/// What each account was asked to pay out and to receive: a requested
/// transfer reaches its sender's key through the `sender` route, and its
/// receiver's through the `receiver` route.
#[derive(Debug, View)]
#[view(state = PartyTotals, event = PartyEvent, sources(Transfer))]
pub struct TransferParties;

impl Folds<Transfer> for TransferParties {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::Requested { from, to, .. } => {
                vec![To::route("sender", from), To::route("receiver", to)]
            }
            _ => vec![],
        }
    }

    fn fold(mut state: PartyTotals, fold: &Fold<'_, Transfer>) -> PartyTotals {
        if let TransferEvent::Requested { amount, .. } = fold.event {
            match fold.route {
                Some("sender") => state.out += *amount,
                _ => state.r#in += *amount,
            }
        }
        state
    }

    fn emit(fold: &Fold<'_, Transfer>, _: &PartyTotals, _: &PartyTotals) -> Vec<PartyEvent> {
        let TransferEvent::Requested { amount, .. } = fold.event else {
            return vec![];
        };
        let amount = *amount;
        vec![match fold.route {
            Some("sender") => PartyEvent::PaysOut { amount },
            _ => PartyEvent::PaidIn { amount },
        }]
    }
}

use super::{Transfer, TransferEvent};
use crate::Cents;
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum PartyEvent {
    PaysOut { amount: Cents },
    PaidIn { amount: Cents },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct PartyTotals {
    pub out: Int,
    pub r#in: Int,
}

/// What each account was asked to pay out and to receive: a requested
/// transfer reaches its sender's key through the `sender` route, and its
/// receiver's through the `receiver` route.
#[derive(Debug)]
pub struct TransferParties;

impl View for TransferParties {
    const NAME: &'static str = "TransferParties";
    type State = PartyTotals;
    type Event = PartyEvent;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Transfer>();
    }
}

impl Folds<Transfer> for TransferParties {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, to, .. } => {
                vec![To::route("sender", from), To::route("receiver", to)]
            }
            _ => vec![],
        }
    }

    fn fold(mut state: PartyTotals, fold: &Fold<'_, Transfer>) -> PartyTotals {
        if let TransferEvent::TransferRequested { amount, .. } = fold.event {
            match fold.route {
                Some("sender") => state.out += *amount,
                _ => state.r#in += *amount,
            }
        }
        state
    }

    fn emit(fold: &Fold<'_, Transfer>, _: &PartyTotals, _: &PartyTotals) -> Vec<PartyEvent> {
        let TransferEvent::TransferRequested { amount, .. } = fold.event else {
            return vec![];
        };
        let amount = *amount;
        vec![match fold.route {
            Some("sender") => PartyEvent::PaysOut { amount },
            _ => PartyEvent::PaidIn { amount },
        }]
    }
}

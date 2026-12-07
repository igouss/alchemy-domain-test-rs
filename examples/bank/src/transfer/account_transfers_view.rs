use super::{Transfer, TransferEvent};
use crate::Cents;
use alchemy_domain_test::prelude::*;

/// Which way a transfer moved money, seen from one account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum Direction {
    In,
    Out,
}

/// Money moved in or out of an account by a transfer.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct TransferMoved {
    pub transfer_id: Str,
    pub amount: Cents,
    pub direction: Direction,
}

/// The transfers touching each account: a request reaches the source
/// through the `out` route and the destination through `in`, so the
/// recipient sees its incoming transfers too.
#[derive(Debug)]
pub struct AccountTransfers;

impl View for AccountTransfers {
    const NAME: &'static str = "AccountTransfers";
    type State = ();
    type Event = TransferMoved;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Transfer>();
    }
}

impl Folds<Transfer> for AccountTransfers {
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, to, .. } => {
                vec![To::route("out", from), To::route("in", to)]
            }
            _ => vec![],
        }
    }

    fn emit(fold: &Fold<'_, Transfer>, (): &(), (): &()) -> Vec<TransferMoved> {
        let TransferEvent::TransferRequested { amount, .. } = fold.event else {
            return vec![];
        };
        let direction = if fold.route == Some("out") { Direction::Out } else { Direction::In };
        vec![TransferMoved { transfer_id: fold.source.id().into(), amount: *amount, direction }]
    }
}

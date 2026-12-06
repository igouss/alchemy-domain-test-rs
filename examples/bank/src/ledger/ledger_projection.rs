use super::{LedgerRow, LedgerStore, MovementKind};
use crate::account::{Account, AccountEvent};
use crate::transfer::{Transfer, TransferEvent};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use std::rc::Rc;

/// Every money movement, one row each, in a store outside the model: a
/// projection with two sources, and named routes (a transfer lands on both
/// accounts, `out` of one and `in` to the other).
#[derive(Debug)]
pub struct Ledger {
    pub store: Rc<LedgerStore>,
}

impl Projection for Ledger {
    const NAME: &'static str = "Ledger";

    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .rewrites::<Account>()
            .from::<Transfer>();
    }
}

impl Ledger {
    fn record(&self, input_id: String, account: &str, kind: MovementKind, amount: Int) {
        self.store.upsert(LedgerRow {
            id: input_id,
            account: account.into(),
            kind,
            amount,
        });
    }
}

impl Rewrites<Account> for Ledger {
    /// The row as the movement now reads, or none for a movement that is gone.
    fn rewrite(&self, input: &Rewritten<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let id = format!("{}:{}", input.envelope.stream, input.envelope.seq);
        match input.after {
            Some(AccountEvent::MoneyDeposited { amount, .. }) => {
                self.record(id, input.key, MovementKind::Deposit, *amount);
            }
            Some(AccountEvent::MoneyWithdrawn { amount, .. }) => {
                self.record(id, input.key, MovementKind::Withdrawal, *amount);
            }
            _ => self.store.remove(&id),
        }
        Ok(())
    }
}

impl Projects<Account> for Ledger {
    fn consumes(event: &AccountEvent) -> bool {
        matches!(
            event,
            AccountEvent::MoneyDeposited { .. } | AccountEvent::MoneyWithdrawn { .. }
        )
    }

    fn project(&self, input: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let id = format!("{}:{}", input.envelope.stream, input.envelope.seq);
        match input.event {
            AccountEvent::MoneyDeposited { amount, .. } => {
                self.record(id, input.key, MovementKind::Deposit, *amount);
            }
            AccountEvent::MoneyWithdrawn { amount, .. } => {
                self.record(id, input.key, MovementKind::Withdrawal, *amount);
            }
            _ => {}
        }
        Ok(())
    }
}

impl Projects<Transfer> for Ledger {
    fn consumes(event: &TransferEvent) -> bool {
        matches!(event, TransferEvent::TransferRequested { .. })
    }

    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, to, .. } => {
                vec![To::route("out", from.clone()), To::route("in", to.clone())]
            }
            _ => Vec::new(),
        }
    }

    fn project(&self, input: &Input<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
        if let TransferEvent::TransferRequested { amount, .. } = input.event {
            let route = input.route.unwrap_or_default();
            let id = format!("{}:{}:{route}", input.envelope.stream, input.envelope.seq);
            let kind = if route == "out" {
                MovementKind::TransferOut
            } else {
                MovementKind::TransferIn
            };
            self.record(id, input.key, kind, *amount);
        }
        Ok(())
    }
}

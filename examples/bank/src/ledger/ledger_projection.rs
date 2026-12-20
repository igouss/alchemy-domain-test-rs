use super::{LedgerRow, LedgerStore, MovementKind};
use crate::Cents;
use crate::account::{Account, AccountEvent};
use crate::transfer::{Transfer, TransferEvent};
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::To;
use alchemy_domain_test::{Defect, Fold, variants};
use std::rc::Rc;

/// Every money movement, one row each, in a store outside the model: a
/// projection with two sources, and named routes (a transfer lands on both
/// accounts, `out` of one and `in` to the other).
#[derive(Debug, Projection)]
#[projection(sources(Account, Transfer), rewrites(Account))]
pub struct Ledger {
    /// The ledger table it writes, which the ledger queries read.
    pub store: Rc<LedgerStore>,
}

impl Ledger {
    fn record(&self, input_id: String, account: &str, kind: MovementKind, amount: Cents) {
        self.store.upsert(LedgerRow { id: input_id, account: account.into(), kind, amount });
    }
}

impl Rewrites<Account> for Ledger {
    /// The row as the movement now reads, or none for a movement that is gone.
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Account>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let id = format!("{}:{}", input.envelope.stream, input.envelope.seq);
        match input.change.after() {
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
    const ON: Variants<AccountEvent> =
        variants![AccountEvent::MoneyDeposited, AccountEvent::MoneyWithdrawn];

    fn project(&mut self, input: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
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
    const ON: Variants<TransferEvent> = variants![TransferEvent::Requested];

    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::Requested { from, to, .. } => {
                vec![To::route("out", from.clone()), To::route("in", to.clone())]
            }
            _ => Vec::new(),
        }
    }

    fn project(&mut self, input: &Fold<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
        if let TransferEvent::Requested { amount, .. } = input.event {
            let route = input.route.unwrap_or_default();
            let id = format!("{}:{}:{route}", input.envelope.stream, input.envelope.seq);
            let kind =
                if route == "out" { MovementKind::TransferOut } else { MovementKind::TransferIn };
            self.record(id, input.key, kind, *amount);
        }
        Ok(())
    }
}

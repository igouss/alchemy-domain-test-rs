//! The rewrites and the compactions.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::rewrite::Batch;
use std::rc::Rc;

use super::{Account, AccountEvent, AccountState, Customer, Tables};

/// Removes a customer's name from an account they opened, and every note on it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForgetOwner {
    pub customer_id: String,
}

impl Rewrite for ForgetOwner {
    const NAME: &'static str = "ForgetOwner";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::Opened, AccountEvent::Noted];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::Opened { customer_id, .. } if *customer_id == self.customer_id => {
                Some(AccountEvent::Opened {
                    customer_id: customer_id.clone(),
                    owner: String::new(),
                })
            }
            AccountEvent::Noted { .. } => None,
            other => Some(other.clone()),
        }
    }
}

/// The same, for an account that has compacted: its roll-up holds the name
/// and counts the notes.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct ForgetOwnerForGood;

impl Rewrite for ForgetOwnerForGood {
    const NAME: &'static str = "ForgetOwnerForGood";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =
        variants![AccountEvent::Opened, AccountEvent::Noted, AccountEvent::BroughtForward,];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::Opened { customer_id, .. } => Some(AccountEvent::Opened {
                customer_id: customer_id.clone(),
                owner: String::new(),
            }),
            AccountEvent::Noted { .. } => None,
            AccountEvent::BroughtForward { state } => Some(AccountEvent::BroughtForward {
                state: AccountState { owner: String::new(), notes: 0, ..state.clone() },
            }),
            deposited @ AccountEvent::Deposited { .. } => Some(deposited.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct DeleteCustomer;

impl Rewrite for DeleteCustomer {
    const NAME: &'static str = "DeleteCustomer";
    type Aggregate = Customer;
    const DELETES: bool = true;
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct DeleteAccount;

impl Rewrite for DeleteAccount {
    const NAME: &'static str = "DeleteAccount";
    type Aggregate = Account;
    const DELETES: bool = true;
}

/// Moves an account to another customer, as if it had always been theirs.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Reassign {
    pub to: String,
}

impl Rewrite for Reassign {
    const NAME: &'static str = "Reassign";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =
        variants![AccountEvent::Opened, AccountEvent::BroughtForward];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::Opened { owner, .. } => {
                AccountEvent::Opened { customer_id: self.to.clone(), owner: owner.clone() }
            }
            AccountEvent::BroughtForward { state } => AccountEvent::BroughtForward {
                state: AccountState { customer_id: self.to.clone(), ..state.clone() },
            },
            other => other.clone(),
        })
    }
}

/// Breaks the account's invariant: nothing may change.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Overdraw;

impl Rewrite for Overdraw {
    const NAME: &'static str = "Overdraw";
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::Deposited];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::Deposited { amount, .. } => {
                AccountEvent::Deposited { amount: *amount, balance: -1 }
            }
            other => other.clone(),
        })
    }
}

// ------------------------------------------------------------ compactions

/// Rolls an account up into one event that carries its state.
#[derive(Debug)]
pub struct BringForward;

impl Compaction for BringForward {
    const NAME: &'static str = "BringForward";
    type Aggregate = Account;
    fn rollup(account: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BroughtForward { state: account.clone() }]
    }
}

/// Loses the account: nothing may change.
#[derive(Debug)]
pub struct Forget;

impl Compaction for Forget {
    const NAME: &'static str = "Forget";
    type Aggregate = Account;
    fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        Vec::new()
    }
}

/// Keeps what a compaction removes in the tables, and compacts an account by
/// itself past `after` events, if given.
pub struct Archive {
    pub tables: Rc<Tables>,
    pub after: Option<u64>,
}

impl Archive {
    /// Records the seqs of the events a compaction archives.
    fn keep(&self, batch: &Batch<'_, Account>) {
        let seqs = (batch.events.iter()).map(|(_, envelope)| envelope.seq).collect();
        (self.tables.archived.borrow_mut()).push((batch.stream.to_string(), seqs));
    }
}

impl Compacts<BringForward> for Archive {
    fn archive(&self, batch: &Batch<'_, Account>) -> Result<(), Defect> {
        self.keep(batch);
        Ok(())
    }
    fn after_events(&self) -> Option<u64> {
        self.after
    }
}

impl Compacts<Forget> for Archive {
    fn archive(&self, batch: &Batch<'_, Account>) -> Result<(), Defect> {
        self.keep(batch);
        Ok(())
    }
    fn after_events(&self) -> Option<u64> {
        self.after
    }
}

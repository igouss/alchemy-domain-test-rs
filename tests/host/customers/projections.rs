//! The projections: into tables outside the model (`Tables`), and into
//! the `Card` stream the model keeps.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::{AccountEvent, AccountSummary, Customer, CustomerEvent, Summary};

/// What a projection's `rewrite` handler was given.
#[derive(Clone, Debug, PartialEq)]
pub enum Rewrote {
    Directory {
        key: String,
        before: Option<CustomerEvent>,
        after: Option<CustomerEvent>,
    },
    Owners {
        key: String,
        before: Option<AccountEvent>,
        after: Option<AccountEvent>,
    },
}

/// The tables the projections write and the compactions archive to.
#[derive(Default)]
pub struct Tables {
    pub directory: RefCell<BTreeMap<String, String>>,
    pub owners: RefCell<BTreeMap<String, String>>,
    pub rewrote: RefCell<Vec<Rewrote>>,
    /// Each archived run: the stream, and the seqs of its events.
    pub archived: RefCell<Vec<(String, Vec<u64>)>>,
}

/// Customers by name, fed by the aggregate.
pub struct Directory {
    pub tables: Rc<Tables>,
}

impl Projection for Directory {
    const NAME: &'static str = "Directory";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Customer>().rewrites::<Customer>();
    }
}

impl Projects<Customer> for Directory {
    fn project(&self, input: &Input<'_, Customer>, _: &mut StreamWrites) -> Result<(), Defect> {
        let CustomerEvent::Registered { name } = input.event;
        (self.tables.directory.borrow_mut()).insert(input.key.to_string(), name.clone());
        Ok(())
    }
}

impl Rewrites<Customer> for Directory {
    fn rewrite(&self, input: &Rewritten<'_, Customer>, _: &mut StreamWrites) -> Result<(), Defect> {
        self.tables.rewrote.borrow_mut().push(Rewrote::Directory {
            key: input.key.to_string(),
            before: input.before.cloned(),
            after: input.after.cloned(),
        });
        let mut directory = self.tables.directory.borrow_mut();
        match input.after {
            Some(CustomerEvent::Registered { name }) => {
                directory.insert(input.key.to_string(), name.clone());
            }
            None => {
                directory.remove(input.key);
            }
        }
        Ok(())
    }
}

/// Each account's owner, fed by the account's summary.
pub struct Owners {
    pub tables: Rc<Tables>,
}

impl Projection for Owners {
    const NAME: &'static str = "Owners";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Emitted<Summary>>()
            .rewrites::<Emitted<Summary>>();
    }
}

impl Projects<Emitted<Summary>> for Owners {
    fn consumes(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::Opened { .. })
    }

    fn project(
        &self,
        input: &Input<'_, Emitted<Summary>>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let AccountEvent::Opened { owner, .. } = input.event {
            (self.tables.owners.borrow_mut()).insert(input.key.to_string(), owner.clone());
        }
        Ok(())
    }
}

impl Rewrites<Emitted<Summary>> for Owners {
    fn rewrite(
        &self,
        input: &Rewritten<'_, Emitted<Summary>>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        self.tables.rewrote.borrow_mut().push(Rewrote::Owners {
            key: input.key.to_string(),
            before: input.before.cloned(),
            after: input.after.cloned(),
        });
        let mut owners = self.tables.owners.borrow_mut();
        match input.after {
            Some(AccountEvent::Opened { owner, .. }) => {
                owners.insert(input.key.to_string(), owner.clone());
            }
            _ => {
                owners.remove(input.key);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CardEvent {
    CardChanged { owner: String, balance: i64 },
}

/// Each account as a card, in a stream the model keeps.
pub struct Card;

impl Stream for Card {
    const NAME: &'static str = "Card";
    type Event = CardEvent;
}

/// Appends an account's card as its summary reads, for each opening and deposit.
#[derive(Default)]
pub struct Cards;

impl Projection for Cards {
    const NAME: &'static str = "Cards";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Emitted<Summary>>()
            .rewrites::<Emitted<Summary>>()
            .writes::<Card>();
    }
}

fn card(summary: &AccountSummary) -> CardEvent {
    CardEvent::CardChanged {
        owner: summary.owner.clone(),
        balance: summary.balance,
    }
}

impl Projects<Emitted<Summary>> for Cards {
    fn consumes(event: &AccountEvent) -> bool {
        matches!(
            event,
            AccountEvent::Opened { .. } | AccountEvent::Deposited { .. }
        )
    }

    fn project(
        &self,
        input: &Input<'_, Emitted<Summary>>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        appends.append::<Card>(card(input.state));
        Ok(())
    }
}

impl Rewrites<Emitted<Summary>> for Cards {
    /// No card for an event that is gone; the card as the account now reads otherwise.
    fn rewrite(
        &self,
        input: &Rewritten<'_, Emitted<Summary>>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let now = input.after.and(input.state).map(card);
        entries.replace::<Card>(now);
        Ok(())
    }
}

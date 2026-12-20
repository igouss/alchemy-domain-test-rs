//! The projections: into tables outside the model (`Tables`), and into
//! the `Card` stream the model keeps.

use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::{Stream, StreamWrites};
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Defect, Fold, Message, variants};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::{AccountEvent, AccountSummary, Customer, CustomerEvent, Summary};

/// What a projection's `rewrite` handler was given.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Rewrote {
    Directory { key: String, before: Option<CustomerEvent>, after: Option<CustomerEvent> },
    Owners { key: String, before: Option<AccountEvent>, after: Option<AccountEvent> },
}

/// The tables the projections write and the compactions archive to.
#[derive(Default)]
pub(crate) struct Tables {
    pub directory: RefCell<BTreeMap<String, String>>,
    pub owners: RefCell<BTreeMap<String, String>>,
    pub rewrote: RefCell<Vec<Rewrote>>,
    /// Each archived run: the stream, and the seqs of its events.
    pub archived: RefCell<Vec<(String, Vec<u64>)>>,
}

/// Customers by name, fed by the aggregate.
#[derive(Projection)]
#[projection(sources(Customer), rewrites(Customer))]
pub(crate) struct Directory {
    pub tables: Rc<Tables>,
}

impl Projects<Customer> for Directory {
    fn project(&mut self, input: &Fold<'_, Customer>, _: &mut StreamWrites) -> Result<(), Defect> {
        let CustomerEvent::Registered { name } = input.event;
        (self.tables.directory.borrow_mut()).insert(input.key.to_string(), name.clone());
        Ok(())
    }
}

impl Rewrites<Customer> for Directory {
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Customer>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        self.tables.rewrote.borrow_mut().push(Rewrote::Directory {
            key: input.key.to_string(),
            before: input.change.before().cloned(),
            after: input.change.after().cloned(),
        });
        let mut directory = self.tables.directory.borrow_mut();
        match input.change.after() {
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
#[derive(Projection)]
#[projection(sources(Emitted<Summary>), rewrites(Emitted<Summary>))]
pub(crate) struct Owners {
    pub tables: Rc<Tables>,
}

impl Projects<Emitted<Summary>> for Owners {
    const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];

    fn project(
        &mut self,
        input: &Fold<'_, Emitted<Summary>>,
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
        &mut self,
        input: &Rewritten<'_, Emitted<Summary>>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        self.tables.rewrote.borrow_mut().push(Rewrote::Owners {
            key: input.key.to_string(),
            before: input.change.before().cloned(),
            after: input.change.after().cloned(),
        });
        let mut owners = self.tables.owners.borrow_mut();
        match input.change.after() {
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
pub(crate) enum CardEvent {
    CardChanged { owner: String, balance: i64 },
}

/// Each account as a card, in a stream the model keeps.
#[derive(Stream)]
#[stream(event = CardEvent)]
pub(crate) struct Card;

/// Appends an account's card as its summary reads, for each opening and deposit.
#[derive(Projection)]
#[projection(sources(Emitted<Summary>), rewrites(Emitted<Summary>), writes(Card))]
pub(crate) struct Cards;

fn card(summary: &AccountSummary) -> CardEvent {
    CardEvent::CardChanged { owner: summary.owner.clone(), balance: summary.balance }
}

impl Projects<Emitted<Summary>> for Cards {
    const ON: Variants<AccountEvent> = variants![AccountEvent::Opened, AccountEvent::Deposited];

    fn project(
        &mut self,
        input: &Fold<'_, Emitted<Summary>>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        appends.append(Card, card(input.state));
        Ok(())
    }
}

impl Rewrites<Emitted<Summary>> for Cards {
    /// No card for an event that is gone; the card as the account now reads otherwise.
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Emitted<Summary>>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let now = input.change.state().map(card);
        entries.replace(Card, now);
        Ok(())
    }
}

//! A model run through a [`Host`], as upstream's tests drive its `InMemory` platform: commands,
//! schedules, sagas, rewrites, decisions and judged reads; the `Bank` fixture the topics share is here.

mod commands;
mod compactions;
mod control;
mod customers;
mod decisions;
mod isolation;
mod oracle;
mod queries;
mod racing;
mod reads;
mod refusals;
mod rewrites;
mod sagas;
mod schedules;
mod settling;

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::{Aggregate, story};
use customers::{
    Account, AccountEvent, Deposit, Note, Open, Register, Tables, customers, customers_with,
};
use std::rc::Rc;

/// Run a host until it is idle.
pub(crate) fn settle(host: &Host) {
    block_on(host.settle()).unwrap();
}

/// Rewrite.test.ts's bank, on a host, with the tables its projections and
/// compactions write.
struct Bank {
    host: Host,
    tables: Rc<Tables>,
}

impl Bank {
    /// The bank, with nothing in it; `BringForward` compacts an account by
    /// itself past `after` events, if given.
    fn new(after: Option<u64>) -> Bank {
        let tables = Rc::new(Tables::default());
        let host = Host::builder(customers(&tables, after)).build().unwrap();
        Bank { host, tables }
    }

    /// The bank, nothing in it, with what `add` registers in place of the
    /// customers' directory.
    fn with(add: impl FnOnce(ModelBuilder) -> ModelBuilder) -> Bank {
        let tables = Rc::new(Tables::default());
        let model = customers_with(&tables, None, add).build().expect("the customers model");
        Bank { host: Host::builder(model).build().unwrap(), tables }
    }

    /// Sam, with one account that has a deposit and two notes, read by
    /// every view and projection (upstream's `seeded`).
    #[story]
    fn seeded() -> Bank {
        let bank = Bank::new(None);
        let host = &bank.host;
        host.send(Register { id: "c-1", name: "Sam" }).unwrap();
        host.send(Open { id: "a-1", customer_id: "c-1", owner: "Sam" }).unwrap();
        host.send(Note { id: "a-1", text: "call Sam back" }).unwrap();
        host.send(Deposit { id: "a-1", amount: 100 }).unwrap();
        host.send(Note { id: "a-1", text: "Sam's birthday" }).unwrap();
        bank.settle();
        bank
    }

    fn settle(&self) {
        settle(&self.host);
    }

    /// An account's stored events, as `(seq, event)`.
    fn stored(&self, id: &str) -> Vec<(u64, AccountEvent)> {
        (self.host.events(Account::at(id)).unwrap().into_iter())
            .map(|stored| (stored.seq, stored.event))
            .collect()
    }

    /// The seqs of an account's stored events, and their tags.
    fn tags(&self, id: &str) -> Vec<(u64, &'static str)> {
        (self.stored(id).into_iter()).map(|(seq, event)| (seq, tag(&event))).collect()
    }
}

fn tag(event: &AccountEvent) -> &'static str {
    match event {
        AccountEvent::Opened { .. } => "Opened",
        AccountEvent::Deposited { .. } => "Deposited",
        AccountEvent::Noted { .. } => "Noted",
        AccountEvent::BroughtForward { .. } => "BroughtForward",
    }
}

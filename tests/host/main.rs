//! A model run outside a story, through a [`Host`]: upstream's `InMemory`
//! platform driven by its tests (Schedule.test.ts's live tests, Saga.test.ts,
//! Rewrite.test.ts's "in memory" ones and its decisions one, and the model
//! refusals of Query.test.ts and Projection.test.ts). The dynamic
//! counterpart, `DynHost`, is tried in `tests/dynamic/hosts.rs`. The fixture the
//! topics share is here; a model only one topic uses is in that topic's file.

mod commands;
mod compactions;
mod control;
mod customers;
mod decisions;
mod queries;
mod refusals;
mod rewrites;
mod sagas;
mod schedules;

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::prelude::*;
use customers::{Account, AccountEvent, Deposit, Note, Open, Register, Tables, customers};
use std::rc::Rc;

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

    /// Sam, with one account that has a deposit and two notes, read by
    /// every view and projection (upstream's `seeded`).
    fn seeded() -> Bank {
        let bank = Bank::new(None);
        let host = &bank.host;
        host.send(register("c-1", "Sam")).unwrap();
        host.send(open("a-1", "c-1", "Sam")).unwrap();
        host.send(note("a-1", "call Sam back")).unwrap();
        host.send(deposit("a-1", 100)).unwrap();
        host.send(note("a-1", "Sam's birthday")).unwrap();
        bank.settle();
        bank
    }

    /// Run the host until it is idle.
    fn settle(&self) {
        block_on(self.host.settle()).unwrap();
    }

    /// An account's stored events, as `(seq, event)`.
    fn stored(&self, id: &str) -> Vec<(u64, AccountEvent)> {
        (self.host.events(&Account::at(id)).into_iter())
            .map(|stored| (stored.seq, stored.event))
            .collect()
    }

    /// The seqs of an account's stored events, and their tags.
    fn tags(&self, id: &str) -> Vec<(u64, &'static str)> {
        (self.stored(id).into_iter())
            .map(|(seq, event)| (seq, tag(&event)))
            .collect()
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

fn register(id: &str, name: &str) -> Register {
    Register {
        id: id.into(),
        name: name.into(),
    }
}

fn open(id: &str, customer_id: &str, owner: &str) -> Open {
    Open {
        id: id.into(),
        customer_id: customer_id.into(),
        owner: owner.into(),
    }
}

fn opened(customer_id: &str, owner: &str) -> AccountEvent {
    AccountEvent::Opened {
        customer_id: customer_id.into(),
        owner: owner.into(),
    }
}

fn deposit(id: &str, amount: i64) -> Deposit {
    Deposit {
        id: id.into(),
        amount,
    }
}

fn note(id: &str, text: &str) -> Note {
    Note {
        id: id.into(),
        text: text.into(),
    }
}

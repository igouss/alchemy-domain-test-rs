//! Rewrites through a host: Rewrite.test.ts's "in memory" tests that
//! compact nothing, on its model (`customers`).

use alchemy_domain_test::host::NotRewritten;
use alchemy_domain_test::host::{Caller, RewriteError};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::rewrite::{InvariantBroken, RewriteOptions, RewriteReceipt};
use std::collections::BTreeMap;

use super::customers::{
    Account, AccountState, AccountSummary, Card, CardEvent, Customer, CustomerDashboard,
    CustomerEvent, CustomerState, Dashboard, DeleteAccount, DeleteCustomer, ForgetOwner, Ledger,
    Overdraw, Reassign, Rewrote, Summary,
};
use super::{AccountEvent, Bank, Deposit, Note, Open, Register};

fn map<V: Clone>(pairs: &[(&str, V)]) -> BTreeMap<String, V> {
    (pairs.iter()).map(|(k, v)| ((*k).to_string(), v.clone())).collect()
}

fn dashboard(name: &str, owners: &[(&str, &str)], balances: &[(&str, i64)]) -> CustomerDashboard {
    let owners: Vec<(&str, String)> =
        (owners.iter()).map(|(k, v)| (*k, (*v).to_string())).collect();
    CustomerDashboard { name: name.into(), owners: map(&owners), balances: map(balances) }
}

/// A key's cards, as `(seq, owner, balance)`.
fn cards(bank: &Bank, id: &str) -> Vec<(u64, String, i64)> {
    (bank.host.entries(Card, id).into_iter())
        .map(|entry| {
            let CardEvent::CardChanged { owner, balance } = entry.event;
            (entry.seq, owner, balance)
        })
        .collect()
}

#[story]
fn forget_sam() -> ForgetOwner {
    ForgetOwner { customer_id: "c-1" }
}

/// Upstream: Rewrite.test.ts "a rewrite changes the events, the state, every view and every projection"
#[test]
#[story]
fn a_rewrite_changes_the_events_the_state_every_view_and_every_projection() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    assert_eq!(bank.tables.owners.borrow()["a-1"], "Sam");

    let receipt = host.rewrite(&a1, forget_sam()).unwrap();
    assert_eq!(receipt.stream.to_string(), "Account/a-1");
    assert_eq!(receipt.changed, 3);
    host.rewritten(&receipt).unwrap();

    // The notes are gone and leave gaps: sequence numbers never change.
    assert_eq!(bank.tags("a-1"), vec![(1, "Opened"), (3, "Deposited")]);
    assert_eq!(
        host.state(&a1),
        AccountState { customer_id: "c-1", owner: String::new(), balance: 100, notes: 0 }
    );
    assert_eq!(
        host.view(Summary, "a-1"),
        Some(AccountSummary { customer_id: "c-1", owner: String::new(), balance: 100 })
    );
    // Through the summary, into the view keyed by the customer.
    assert_eq!(
        host.view(Dashboard, "c-1"),
        Some(dashboard("Sam", &[("a-1", "")], &[("a-1", 100)]))
    );
    // Through the summary, into a projection's `rewrite` handler.
    assert_eq!(bank.tables.owners.borrow()["a-1"], "");
    assert_eq!(
        *bank.tables.rewrote.borrow(),
        vec![Rewrote::Owners {
            key: "a-1",
            before: Some(AccountEvent::Opened { customer_id: "c-1", owner: "Sam" }),
            after: Some(AccountEvent::Opened { customer_id: "c-1", owner: "" }),
        }]
    );
    // Through the summary and a projection, into the entries of a stream: each keeps its seq.
    assert_eq!(cards(&bank, "a-1"), vec![(1, String::new(), 0), (2, String::new(), 100)]);

    // The instance takes commands again, at the version it had.
    let next = host.send(Deposit { id: "a-1", amount: 5 }).unwrap();
    assert_eq!(next.commits[0].version, 5);
    assert_eq!(next.reply, 105);
    bank.settle();
    assert_eq!(
        cards(&bank, "a-1"),
        vec![(1, String::new(), 0), (2, String::new(), 100), (3, String::new(), 105)]
    );
}

/// Upstream: Rewrite.test.ts "a rewrite runs once per id, and changes nothing the second time"
#[test]
fn a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    let by = |id: &str| RewriteOptions::id(id);
    let first = (host.rewrite_with(&a1, forget_sam(), by("forget-1"), &Caller::new())).unwrap();
    let again = (host.rewrite_with(&a1, forget_sam(), by("forget-1"), &Caller::new())).unwrap();
    assert_eq!(again, first);
    let second = (host.rewrite_with(&a1, forget_sam(), by("forget-2"), &Caller::new())).unwrap();
    assert_eq!(second.changed, 0);
    host.rewritten(&second).unwrap();
}

#[test]
#[story]
fn rewritten_names_a_run_that_never_ran() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let ran = host.rewrite(&Account::at("a-1"), forget_sam()).unwrap();
    let receipt = RewriteReceipt { rewrite_id: "elsewhere", ..ran };
    assert_eq!(
        host.rewritten(&receipt),
        Err(NotRewritten::NeverRan {
            stream: Account::at("a-1").stream(),
            rewrite_id: "elsewhere",
        })
    );
}

/// Upstream: Rewrite.test.ts "a rewrite that breaks an invariant changes nothing"
#[test]
#[story]
fn a_rewrite_that_breaks_an_invariant_changes_nothing() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let before = bank.stored("a-1");
    let refused = host.rewrite(&Account::at("a-1"), Overdraw).unwrap_err();
    let RewriteError::InvariantBroken(broken) = refused else {
        panic!("expected InvariantBroken, got {refused:?}");
    };
    assert_eq!(
        broken,
        InvariantBroken {
            aggregate: "Account",
            id: "a-1",
            rewrite: "Overdraw",
            invariant: "neverOverdrawn",
        }
    );
    assert_eq!(bank.stored("a-1"), before);
    assert_eq!(host.state(&Account::at("a-1")).balance, 100);
    // It let go of the instance.
    host.send(Deposit { id: "a-1", amount: 1 }).unwrap();
}

/// Upstream: Rewrite.test.ts "deleting an instance removes it from every view and projection"
#[test]
#[story]
fn deleting_an_instance_removes_it_from_every_view_and_projection() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let c1 = Customer::at("c-1");
    assert_eq!(bank.tables.directory.borrow()["c-1"], "Sam");

    let receipt = host.rewrite(&c1, DeleteCustomer).unwrap();
    assert_eq!(receipt.changed, 1);
    host.rewritten(&receipt).unwrap();

    assert_eq!(host.events(&c1).len(), 0);
    assert_eq!(host.state(&c1), CustomerState::default());
    assert!(!bank.tables.directory.borrow().contains_key("c-1"));
    assert_eq!(
        *bank.tables.rewrote.borrow(),
        vec![Rewrote::Directory {
            key: "c-1",
            before: Some(CustomerEvent::Registered { name: "Sam" }),
            after: None,
        }]
    );
    // The dashboard still has the account's part, and no name.
    assert_eq!(
        host.view(Dashboard, "c-1"),
        Some(dashboard("", &[("a-1", "Sam")], &[("a-1", 100)]))
    );
    // Its id is not reused for another history: the next event follows the last.
    let next = host.send(Register { id: "c-1", name: "New" }).unwrap();
    assert_eq!(next.commits[0].version, 2);
}

/// Upstream: Rewrite.test.ts "a rewrite that moves an event to another key takes it from one and gives it to the other"
#[test]
#[story]
fn a_rewrite_that_moves_an_event_to_another_key_takes_it_from_one_and_gives_it_to_the_other() {
    let bank = Bank::seeded();
    let host = &bank.host;
    host.send(Register { id: "c-2", name: "Kim" }).unwrap();
    bank.settle();

    let receipt = host.rewrite(&Account::at("a-1"), Reassign { to: "c-2" }).unwrap();
    host.rewritten(&receipt).unwrap();

    assert_eq!(host.view(Dashboard, "c-1"), Some(dashboard("Sam", &[], &[])));
    assert_eq!(
        host.view(Dashboard, "c-2"),
        Some(dashboard("Kim", &[("a-1", "Sam")], &[("a-1", 100)]))
    );
    assert_eq!(
        *bank.tables.rewrote.borrow(),
        vec![Rewrote::Owners {
            key: "a-1",
            before: Some(AccountEvent::Opened { customer_id: "c-1", owner: "Sam" }),
            after: Some(AccountEvent::Opened { customer_id: "c-2", owner: "Sam" }),
        }]
    );
    // What the account does next reaches its new customer only.
    let next = host.send(Deposit { id: "a-1", amount: 1 }).unwrap();
    bank.settle();
    assert_eq!(next.commits[0].version, 5);
    assert_eq!(
        host.view(Dashboard, "c-2"),
        Some(dashboard("Kim", &[("a-1", "Sam")], &[("a-1", 101)]))
    );
    assert_eq!(host.view(Dashboard, "c-1"), Some(dashboard("Sam", &[], &[])));
}

/// Upstream: Rewrite.test.ts "deleting an instance empties the views and projections built from it alone"
#[test]
fn deleting_an_instance_empties_the_views_and_projections_built_from_it_alone() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let receipt = host.rewrite(&Account::at("a-1"), DeleteAccount).unwrap();
    assert_eq!(receipt.changed, 4);
    host.rewritten(&receipt).unwrap();

    assert_eq!(bank.tags("a-1"), Vec::<(u64, &str)>::new());
    assert_eq!(host.view(Summary, "a-1"), None);
    assert_eq!(host.view(Dashboard, "c-1"), Some(dashboard("Sam", &[], &[])));
    assert!(!bank.tables.owners.borrow().contains_key("a-1"));
    assert_eq!(cards(&bank, "a-1"), Vec::new());
}

/// Upstream: Rewrite.test.ts "a rewrite of one instance folds a key fed by hundreds of them again"
#[test]
#[story]
fn a_rewrite_of_one_instance_folds_a_key_fed_by_hundreds_of_them_again() {
    let bank = Bank::new(None);
    let host = &bank.host;
    for i in 0..250 {
        let id = format!("w-{i}");
        host.send(Open { id: id.clone(), customer_id: "c-9", owner: id.clone() }).unwrap();
        host.send(Note { id: id.clone(), text: "hello" }).unwrap();
        host.send(Deposit { id, amount: 2 }).unwrap();
    }
    bank.settle();
    let forget = ForgetOwner { customer_id: "c-9" };
    let receipt = host.rewrite(&Account::at("w-7"), forget).unwrap();
    host.rewritten(&receipt).unwrap();

    let ledger = host.view(Ledger, "all").unwrap();
    assert_eq!(ledger.total, 500);
    assert_eq!(ledger.notes, 249);
    assert_eq!(ledger.owners["w-7"], "");
    assert_eq!((ledger.owners.values()).filter(|owner| !owner.is_empty()).count(), 249);
    // The key goes on from there.
    host.send(Deposit { id: "w-7", amount: 1 }).unwrap();
    bank.settle();
    assert_eq!(host.view(Ledger, "all").unwrap().total, 501);
}

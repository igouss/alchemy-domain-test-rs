//! Compactions through a host: Rewrite.test.ts's "in memory" tests that
//! compact, on its model (`customers`), and a compaction's `after`.

use alchemy_domain_test::host::CompactError;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::rewrite::CompactReceipt;

use super::customers::{
    Account, AccountState, AccountSummary, BringForward, Dashboard, DeleteAccount, Forget,
    ForgetOwnerForGood, Holders, Ledger, Reassign, Summary, Totals,
};
use super::{Bank, deposit, open};
use std::collections::BTreeMap;

fn owners(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    (pairs.iter())
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// The archived runs, as `(stream, seqs)`.
fn archived(bank: &Bank) -> Vec<(String, Vec<u64>)> {
    bank.tables.archived.borrow().clone()
}

#[test]
fn a_compaction_replaces_the_history_with_its_roll_up_and_hands_over_what_it_removes() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    let before = host.state(&a1);

    let lossy = host.compact::<Forget>(&a1).unwrap_err();
    assert!(matches!(lossy, CompactError::Lossy(_)), "{lossy:?}");
    assert_eq!(bank.stored("a-1").len(), 4);

    let receipt = host.compact::<BringForward>(&a1).unwrap();
    assert_eq!(
        receipt,
        CompactReceipt {
            stream: a1.stream(),
            version: 5,
            compacted: 4
        }
    );
    assert_eq!(bank.tags("a-1"), vec![(5, "BroughtForward")]);
    assert_eq!(host.state(&a1), before);
    assert_eq!(
        archived(&bank),
        vec![("Account/a-1".into(), vec![1, 2, 3, 4])]
    );
    // Projections keep what they built, and commands go on.
    assert_eq!(bank.tables.owners.borrow()["a-1"], "Sam");
    let next = host.send(deposit("a-1", 1)).unwrap();
    assert_eq!(next.reply, 101);
    bank.settle();
    assert_eq!(
        host.view::<Summary>("a-1"),
        Some(AccountSummary {
            customer_id: "c-1".into(),
            owner: "Sam".into(),
            balance: 101
        })
    );
    // Nothing to do when nothing was committed since.
    host.compact::<BringForward>(&a1).unwrap();
}

#[test]
fn a_view_fed_by_many_instances_keeps_what_it_built_when_one_of_them_compacts() {
    let bank = Bank::seeded();
    let host = &bank.host;
    host.send(open("a-2", "c-1", "Sam")).unwrap();
    host.send(deposit("a-2", 50)).unwrap();
    bank.settle();
    host.compact::<BringForward>(&Account::at("a-1")).unwrap();
    host.send(deposit("a-1", 1)).unwrap();
    bank.settle();
    // The roll-up stands for events the key holds: it adds nothing to them.
    assert_eq!(
        host.view::<Ledger>("all"),
        Some(Totals {
            total: 151,
            notes: 2,
            owners: owners(&[("a-1", "Sam"), ("a-2", "Sam")]),
        })
    );
}

#[test]
fn a_rewrite_after_a_compaction_reaches_the_events_a_view_kept() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.compact::<BringForward>(&a1).unwrap();
    let receipt = host.rewrite(&a1, ForgetOwnerForGood).unwrap();
    // The roll-up is all the instance holds.
    assert_eq!(receipt.changed, 1);
    host.rewritten(&receipt).unwrap();

    assert_eq!(
        host.state(&a1),
        AccountState {
            customer_id: "c-1".into(),
            owner: String::new(),
            balance: 100,
            notes: 0
        }
    );
    assert_eq!(
        host.view::<Summary>("a-1"),
        Some(AccountSummary {
            customer_id: "c-1".into(),
            owner: String::new(),
            balance: 100
        })
    );
    assert_eq!(
        host.view::<Ledger>("all"),
        Some(Totals {
            total: 100,
            notes: 0,
            owners: owners(&[("a-1", "")]),
        })
    );
    // Through the summary, into the view keyed by the customer.
    let dashboard = host.view::<Dashboard>("c-1").unwrap();
    assert_eq!(dashboard.name, "Sam");
    assert_eq!(dashboard.owners, owners(&[("a-1", "")]));
    assert_eq!(
        dashboard.balances,
        BTreeMap::from([("a-1".to_string(), 100)])
    );
}

#[test]
fn a_rewrite_after_a_compaction_that_moves_an_event_takes_the_kept_copy_from_one_key_and_the_roll_up_reaches_the_other()
 {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.compact::<BringForward>(&a1).unwrap();
    let receipt = host.rewrite(&a1, Reassign { to: "c-2".into() }).unwrap();
    host.rewritten(&receipt).unwrap();

    assert_eq!(host.view::<Holders>("c-1"), None);
    // It never held the account's events: the roll-up stands for them.
    let c2 = host.view::<Holders>("c-2").unwrap();
    assert_eq!(c2.owners, owners(&[("a-1", "Sam")]));
}

#[test]
fn deleting_an_instance_that_has_compacted_empties_the_views_built_from_it() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.send(open("a-2", "c-1", "Sam")).unwrap();
    host.send(deposit("a-2", 50)).unwrap();
    bank.settle();
    host.compact::<BringForward>(&a1).unwrap();
    let receipt = host.rewrite(&a1, DeleteAccount).unwrap();
    host.rewritten(&receipt).unwrap();

    assert_eq!(bank.tags("a-1"), Vec::<(u64, &str)>::new());
    assert_eq!(host.view::<Summary>("a-1"), None);
    // The other account's events stay where they were.
    assert_eq!(
        host.view::<Ledger>("all"),
        Some(Totals {
            total: 50,
            notes: 0,
            owners: owners(&[("a-2", "Sam")]),
        })
    );
    let dashboard = host.view::<Dashboard>("c-1").unwrap();
    assert_eq!(
        dashboard.balances,
        BTreeMap::from([("a-2".to_string(), 50)])
    );
}

#[test]
fn an_instance_compacts_by_itself_once_it_holds_more_events_than_its_compaction_allows() {
    let bank = Bank::new(Some(4));
    let host = &bank.host;
    host.send(open("a-2", "c-2", "Kim")).unwrap();
    for _ in 0..3 {
        host.send(deposit("a-2", 1)).unwrap();
    }
    // Four events: as many as it allows.
    assert_eq!(archived(&bank), Vec::new());
    assert_eq!(bank.stored("a-2").len(), 4);
    host.send(deposit("a-2", 1)).unwrap();
    // Five: one more.
    assert_eq!(
        archived(&bank),
        vec![("Account/a-2".into(), vec![1, 2, 3, 4, 5])]
    );
    assert_eq!(bank.tags("a-2"), vec![(6, "BroughtForward")]);
    assert_eq!(host.state(&Account::at("a-2")).balance, 4);
    // It counts from the roll-up on.
    for _ in 0..4 {
        host.send(deposit("a-2", 1)).unwrap();
    }
    assert_eq!(archived(&bank).len(), 1);
    host.send(deposit("a-2", 1)).unwrap();
    assert_eq!(archived(&bank).len(), 2);
    assert_eq!(bank.tags("a-2"), vec![(12, "BroughtForward")]);
}

//! Compactions through a host: Rewrite.test.ts's "in memory" tests that
//! compact, on its model (`customers`), and a compaction's `after`.

use alchemy_domain_test::rewrite::{Batch, CompactReceipt, Compaction, Compacts};
use alchemy_domain_test::{Aggregate, Block, Defect, story};

use super::customers::{
    Account, AccountState, AccountSummary, BringForward, Dashboard, DeleteAccount, Forget,
    ForgetOwnerForGood, Holders, Ledger, Reassign, Summary, Totals,
};
use super::{AccountEvent, Bank, Deposit, Open};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

fn owners(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    (pairs.iter()).map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
}

/// The archived runs, as `(stream, seqs)`.
fn archived(bank: &Bank) -> Vec<(String, Vec<u64>)> {
    bank.tables.archived.borrow().clone()
}

/// Upstream: Rewrite.test.ts "a compaction replaces the history with its roll-up and hands over what it removes"
#[test]
#[story]
fn a_compaction_replaces_the_history_with_its_roll_up_and_hands_over_what_it_removes() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    let before = host.state(&a1).unwrap();

    let lossy = host.compact(&a1, Forget).unwrap_err();
    assert_eq!(
        format!("{lossy:?}"),
        r#"Lossy(CompactionLossy { aggregate: "Account", id: "a-1", compaction: "Forget" })"#
    );
    assert_eq!(bank.stored("a-1").len(), 4);

    let receipt = host.compact(&a1, BringForward).unwrap();
    assert_eq!(receipt, CompactReceipt { stream: a1.stream(), version: 5, compacted: 4 });
    assert_eq!(bank.tags("a-1"), vec![(5, "BroughtForward")]);
    assert_eq!(host.state(&a1).unwrap(), before);
    assert_eq!(archived(&bank), vec![("Account/a-1".into(), vec![1, 2, 3, 4])]);
    // Projections keep what they built, and commands go on.
    assert_eq!(bank.tables.owners.borrow()["a-1"], "Sam");
    let next = host.send(Deposit { id: "a-1", amount: 1 }).unwrap();
    assert_eq!(next.reply, 101);
    bank.settle();
    assert_eq!(
        host.view(Summary, "a-1").unwrap(),
        Some(AccountSummary { customer_id: "c-1", owner: "Sam", balance: 101 })
    );
    // Nothing to do when nothing was committed since.
    host.compact(&a1, BringForward).unwrap();
}

/// Upstream: Rewrite.test.ts "a view fed by many instances keeps what it built when one of them compacts"
#[test]
#[story]
fn a_view_fed_by_many_instances_keeps_what_it_built_when_one_of_them_compacts() {
    let bank = Bank::seeded();
    let host = &bank.host;
    host.send(Open { id: "a-2", customer_id: "c-1", owner: "Sam" }).unwrap();
    host.send(Deposit { id: "a-2", amount: 50 }).unwrap();
    bank.settle();
    host.compact(&Account::at("a-1"), BringForward).unwrap();
    host.send(Deposit { id: "a-1", amount: 1 }).unwrap();
    bank.settle();
    // The roll-up stands for events the key holds: it adds nothing to them.
    assert_eq!(
        host.view(Ledger, "all").unwrap(),
        Some(Totals { total: 151, notes: 2, owners: owners(&[("a-1", "Sam"), ("a-2", "Sam")]) })
    );
}

/// Upstream: Rewrite.test.ts "a rewrite after a compaction reaches the events a view kept"
#[test]
#[story]
fn a_rewrite_after_a_compaction_reaches_the_events_a_view_kept() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.compact(&a1, BringForward).unwrap();
    let receipt = host.rewrite(&a1, ForgetOwnerForGood).unwrap();
    // The roll-up is all the instance holds.
    assert_eq!(receipt.changed, 1);
    host.rewritten(&receipt).unwrap();

    assert_eq!(
        host.state(&a1).unwrap(),
        AccountState { customer_id: "c-1", owner: String::new(), balance: 100, notes: 0 }
    );
    assert_eq!(
        host.view(Summary, "a-1").unwrap(),
        Some(AccountSummary { customer_id: "c-1", owner: String::new(), balance: 100 })
    );
    assert_eq!(
        host.view(Ledger, "all").unwrap(),
        Some(Totals { total: 100, notes: 0, owners: owners(&[("a-1", "")]) })
    );
    // Through the summary, into the view keyed by the customer.
    let dashboard = host.view(Dashboard, "c-1").unwrap().unwrap();
    assert_eq!(dashboard.name, "Sam");
    assert_eq!(dashboard.owners, owners(&[("a-1", "")]));
    assert_eq!(dashboard.balances, BTreeMap::from([("a-1".to_string(), 100)]));
}

/// Upstream: Rewrite.test.ts "a rewrite after a compaction that moves an event takes the kept copy from one key, and the roll-up reaches the other"
#[test]
#[story]
fn a_rewrite_after_a_compaction_that_moves_an_event_takes_the_kept_copy_from_one_key_and_the_roll_up_reaches_the_other()
 {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.compact(&a1, BringForward).unwrap();
    let receipt = host.rewrite(&a1, Reassign { to: "c-2" }).unwrap();
    host.rewritten(&receipt).unwrap();

    assert_eq!(host.view(Holders, "c-1").unwrap(), None);
    // It never held the account's events: the roll-up stands for them.
    let c2 = host.view(Holders, "c-2").unwrap().unwrap();
    assert_eq!(c2.owners, owners(&[("a-1", "Sam")]));
}

/// Upstream: Rewrite.test.ts "deleting an instance that has compacted empties the views built from it"
#[test]
#[story]
fn deleting_an_instance_that_has_compacted_empties_the_views_built_from_it() {
    let bank = Bank::seeded();
    let host = &bank.host;
    let a1 = Account::at("a-1");
    host.send(Open { id: "a-2", customer_id: "c-1", owner: "Sam" }).unwrap();
    host.send(Deposit { id: "a-2", amount: 50 }).unwrap();
    bank.settle();
    host.compact(&a1, BringForward).unwrap();
    let receipt = host.rewrite(&a1, DeleteAccount).unwrap();
    host.rewritten(&receipt).unwrap();

    assert_eq!(bank.tags("a-1"), Vec::<(u64, &str)>::new());
    assert_eq!(host.view(Summary, "a-1").unwrap(), None);
    // The other account's events stay where they were.
    assert_eq!(
        host.view(Ledger, "all").unwrap(),
        Some(Totals { total: 50, notes: 0, owners: owners(&[("a-2", "Sam")]) })
    );
    let dashboard = host.view(Dashboard, "c-1").unwrap().unwrap();
    assert_eq!(dashboard.balances, BTreeMap::from([("a-2".to_string(), 50)]));
}

/// Upstream: Rewrite.test.ts "an instance compacts by itself once it holds more events than its Layer allows"
#[test]
#[story]
fn an_instance_compacts_by_itself_once_it_holds_more_events_than_its_compaction_allows() {
    let bank = Bank::new(Some(4));
    let host = &bank.host;
    host.send(Open { id: "a-2", customer_id: "c-2", owner: "Kim" }).unwrap();
    for _ in 0..3 {
        host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    }
    // Four events: as many as it allows.
    assert_eq!(archived(&bank), Vec::new());
    assert_eq!(bank.stored("a-2").len(), 4);
    host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    // Five: one more.
    assert_eq!(archived(&bank), vec![("Account/a-2".into(), vec![1, 2, 3, 4, 5])]);
    assert_eq!(bank.tags("a-2"), vec![(6, "BroughtForward")]);
    assert_eq!(host.state(&Account::at("a-2")).unwrap().balance, 4);
    // It counts from the roll-up on.
    for _ in 0..4 {
        host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    }
    assert_eq!(archived(&bank).len(), 1);
    host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    assert_eq!(archived(&bank).len(), 2);
    assert_eq!(bank.tags("a-2"), vec![(12, "BroughtForward")]);
}

/// How many times `Vanish` was asked for a roll-up.
static VANISHINGS: AtomicUsize = AtomicUsize::new(0);

/// Rolls an account up into nothing: it loses the account.
#[derive(Debug, Block)]
struct Vanish;

impl Compaction for Vanish {
    type Aggregate = Account;
    fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        VANISHINGS.fetch_add(1, Ordering::SeqCst);
        Vec::new()
    }
}

/// Compacts an account by itself past two events.
struct VanishesPastTwo;

impl Compacts<Vanish> for VanishesPastTwo {
    fn after_events(&self) -> Option<u64> {
        Some(2)
    }
}

#[test]
#[story]
fn an_instance_past_its_compactions_after_events_keeps_its_events_when_the_roll_up_would_lose_state()
 {
    let bank = Bank::with(|model| model.compaction(Vanish, |_| VanishesPastTwo));
    let host = &bank.host;
    host.send(Open { id: "a-2", customer_id: "c-2", owner: "Kim" }).unwrap();
    for _ in 0..3 {
        host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    }
    assert_eq!(
        bank.tags("a-2"),
        vec![(1, "Opened"), (2, "Deposited"), (3, "Deposited"), (4, "Deposited")]
    );
    assert_eq!(host.state(&Account::at("a-2")).unwrap().balance, 3);
    assert_eq!(host.failures(), Vec::new());
    assert!(VANISHINGS.load(Ordering::SeqCst) > 0, "the account never tried to compact");
}

/// Rolls an account up as `BringForward` does.
#[derive(Debug, Block)]
struct Shelve;

impl Compaction for Shelve {
    type Aggregate = Account;
    fn rollup(account: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BroughtForward { state: account.clone() }]
    }
}

/// Compacts an account by itself past two events, into an archive that is down.
struct ShelfDown;

impl Compacts<Shelve> for ShelfDown {
    fn archive(&self, _: &Batch<'_, Account>) -> Result<(), Defect> {
        Err(Defect::new("the archive is down"))
    }
    fn after_events(&self) -> Option<u64> {
        Some(2)
    }
}

#[test]
#[story]
fn a_failing_archive_of_an_instance_compacting_by_itself_is_a_failure_of_the_run_and_the_commit_stands()
 {
    let bank = Bank::with(|model| model.compaction(Shelve, |_| ShelfDown));
    let host = &bank.host;
    host.send(Open { id: "a-2", customer_id: "c-2", owner: "Kim" }).unwrap();
    host.send(Deposit { id: "a-2", amount: 1 }).unwrap();
    assert_eq!(host.failures(), Vec::new());
    let third = host.send(Deposit { id: "a-2", amount: 1 }).unwrap();

    assert_eq!(third.reply, 2);
    assert_eq!(bank.tags("a-2"), vec![(1, "Opened"), (2, "Deposited"), (3, "Deposited")]);
    let failures: Vec<String> = (host.failures().iter()).map(ToString::to_string).collect();
    assert_eq!(
        failures,
        ["compaction Shelve of Account/a-2 died: Shelve failed: the archive is down"]
    );
}

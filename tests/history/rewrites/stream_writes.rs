//! A projection's handlers write to its streams as upstream's `streamHost` does: each appends for
//! its input or replaces what was appended for it, in the order it writes.

use crate::opened::opened_by;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{Aggregate, Defect, Fold, InMemory, Model, Story, story};
use bank_domain::*;

fn balance_of(event: &AccountEvent) -> Option<i64> {
    match event {
        AccountEvent::MoneyDeposited { balance_after, .. } => Some(*balance_after),
        _ => None,
    }
}

/// A card per deposit, written in two goes: a draft, then the card in its
/// place. A rewrite restates the card in its place and appends a note of it
/// at the end.
#[derive(Projection)]
#[projection(sources(Account), rewrites(Account), writes(BalanceCard))]
struct Redrafted;

impl Projects<Account> for Redrafted {
    fn project(
        &mut self,
        input: &Fold<'_, Account>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(balance) = balance_of(input.event) {
            writes
                .append(BalanceCard, BalanceCardEvent::BalanceChanged { balance, movements: 0 })
                .replace(BalanceCard, [BalanceCardEvent::BalanceChanged { balance, movements: 1 }]);
        }
        Ok(())
    }
}

impl Rewrites<Account> for Redrafted {
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Account>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(balance) = input.change.after().and_then(balance_of) {
            writes
                .replace(BalanceCard, [BalanceCardEvent::BalanceChanged { balance, movements: 2 }])
                .append(BalanceCard, BalanceCardEvent::BalanceChanged { balance, movements: 3 });
        }
        Ok(())
    }
}

fn model() -> Model {
    Model::builder("Accounts")
        .aggregate(Account)
        .projection(|_| Redrafted)
        .stream(BalanceCard)
        .rewrite::<RestateBalances>()
        .build()
        .expect("a model")
}

// Stream.ts `rewrite` in a write handler: it replaces what the handler
// appended for its input a moment before (Platform.ts `reviseEntries`),
// and nothing appended for another input.
#[test]
#[story]
fn a_write_handler_replaces_what_it_appended_for_its_input() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
            ],
        )
        .streamed(
            BalanceCard,
            "sam-1",
            [
                BalanceCardEvent::BalanceChanged { balance: 100, movements: 1 },
                BalanceCardEvent::BalanceChanged { balance: 150, movements: 1 },
            ],
        )
        .check_on(&InMemory::new(model()));
}

// Stream.ts `append` in a rewrite handler: the input a rewrite changed is a
// new row of the key's input log (InMemory.ts `reviseIntake`), so its append
// is admitted after every entry the key has, with the next seq.
#[test]
#[story]
fn a_rewrite_handler_appends_after_every_entry() {
    let sam = Account::at("sam-1");
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
            ],
        )
        .streamed(
            BalanceCard,
            "sam-1",
            [
                BalanceCardEvent::BalanceChanged { balance: 100, movements: 1 },
                BalanceCardEvent::BalanceChanged { balance: 150, movements: 1 },
            ],
        )
        .rewrite(&sam, RestateBalances { balance_after: 7 })
        .streamed(
            BalanceCard,
            "sam-1",
            [
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 3 },
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 3 },
            ],
        )
        .check_on(&InMemory::new(model()));
    Story::new()
        .given(
            &sam,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
                AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
            ],
        )
        .rewrite(&sam, RestateBalances { balance_after: 7 })
        .streamed(
            BalanceCard,
            "sam-1",
            [
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 2 },
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 2 },
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 3 },
                BalanceCardEvent::BalanceChanged { balance: 7, movements: 3 },
            ],
        )
        .check_on(&InMemory::new(model()));
}

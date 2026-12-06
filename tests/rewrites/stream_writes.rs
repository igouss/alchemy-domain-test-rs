//! A projection's handlers write to its streams as upstream's do (Model.ts
//! `streamHost`): either one appends for its input, or replaces what was
//! appended for it, in the order it writes.

use super::{deposited, opened};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use bank_domain::*;

fn card(balance: impl Into<Int>, movements: u32) -> CardEvent {
    CardEvent::BalanceChanged {
        balance: balance.into(),
        movements,
    }
}

fn balance_of(event: &AccountEvent) -> Option<Int> {
    match event {
        AccountEvent::MoneyDeposited { balance_after, .. } => Some(*balance_after),
        _ => None,
    }
}

/// A card per deposit, written in two goes: a draft, then the card in its
/// place. A rewrite restates the card in its place and appends a note of it
/// at the end.
#[derive(Default)]
struct Redrafted;

impl Projection for Redrafted {
    const NAME: &'static str = "Redrafted";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .rewrites::<Account>()
            .writes::<AccountCard>();
    }
}

impl Projects<Account> for Redrafted {
    fn project(&self, input: &Input<'_, Account>, writes: &mut StreamWrites) -> Result<(), Defect> {
        if let Some(balance) = balance_of(input.event) {
            writes
                .append::<AccountCard>(card(balance, 0))
                .replace::<AccountCard>([card(balance, 1)]);
        }
        Ok(())
    }
}

impl Rewrites<Account> for Redrafted {
    fn rewrite(
        &self,
        input: &Rewritten<'_, Account>,
        writes: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(balance) = input.after.and_then(balance_of) {
            writes
                .replace::<AccountCard>([card(balance, 2)])
                .append::<AccountCard>(card(balance, 3));
        }
        Ok(())
    }
}

fn model() -> Model {
    Model::builder("Accounts")
        .aggregate::<Account>()
        .projection::<Redrafted>()
        .stream::<AccountCard>()
        .rewrite::<RestateBalances>()
        .build()
        .expect("a model")
}

// Stream.ts `rewrite` in a write handler: it replaces what the handler
// appended for its input a moment before (Platform.ts `reviseEntries`),
// and nothing appended for another input.
#[test]
fn a_write_handler_replaces_what_it_appended_for_its_input() {
    let sam = Account::at("sam-1");
    Story::new(model())
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(100, 100), deposited(50, 150)],
        )
        .streamed::<AccountCard, _>("sam-1", [card(100, 1), card(150, 1)])
        .check();
}

// Stream.ts `append` in a rewrite handler: the input a rewrite changed is a
// new row of the key's input log (InMemory.ts `reviseIntake`), so its append
// is admitted after every entry the key has, with the next seq.
#[test]
fn a_rewrite_handler_appends_after_every_entry() {
    let sam = Account::at("sam-1");
    Story::new(model())
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(100, 100), deposited(50, 150)],
        )
        .streamed::<AccountCard, _>("sam-1", [card(100, 1), card(150, 1)])
        .rewrite(
            &sam,
            RestateBalances {
                balance_after: 7.into(),
            },
        )
        .streamed::<AccountCard, _>("sam-1", [card(7, 3), card(7, 3)])
        .check();
    Story::new(model())
        .scenario()
        .given(
            &sam,
            [opened("sam"), deposited(100, 100), deposited(50, 150)],
        )
        .rewrite(
            &sam,
            RestateBalances {
                balance_after: 7.into(),
            },
        )
        .streamed::<AccountCard, _>("sam-1", [card(7, 2), card(7, 2), card(7, 3), card(7, 3)])
        .check();
}

use super::{Account, AccountCard, AccountEvent, CardEvent};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};

/// Appends a new card to an account's `AccountCard` stream whenever its
/// balance moves: one entry per movement, numbered by the input's position
/// in the key's input log (a restated card by the rewrite's row of it).
#[derive(Debug, Default)]
pub struct AccountCards;

impl Projection for AccountCards {
    const NAME: &'static str = "AccountCards";

    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .rewrites::<Account>()
            .writes::<AccountCard>();
    }
}

fn card(event: &AccountEvent, position: u64) -> Option<CardEvent> {
    match event {
        AccountEvent::MoneyDeposited { balance_after, .. }
        | AccountEvent::MoneyWithdrawn { balance_after, .. } => Some(CardEvent::BalanceChanged {
            balance: *balance_after,
            movements: u32::try_from(position).unwrap_or(u32::MAX),
        }),
        _ => None,
    }
}

impl Rewrites<Account> for AccountCards {
    /// The card as the movement now reads, or none for a movement that is gone.
    fn rewrite(
        &self,
        input: &Rewritten<'_, Account>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace::<AccountCard>(input.after.and_then(|event| card(event, input.position)));
        Ok(())
    }
}

impl Projects<Account> for AccountCards {
    fn consumes(event: &AccountEvent) -> bool {
        matches!(
            event,
            AccountEvent::MoneyDeposited { .. } | AccountEvent::MoneyWithdrawn { .. }
        )
    }

    fn project(
        &self,
        input: &Input<'_, Account>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(card) = card(input.event, input.position) {
            appends.append::<AccountCard>(card);
        }
        Ok(())
    }
}

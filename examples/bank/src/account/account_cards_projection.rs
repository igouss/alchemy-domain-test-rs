use super::{Account, AccountCard, AccountEvent, CardEvent};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};

/// Appends a new card to an account's `AccountCard` stream whenever its
/// balance moves: one entry per movement, numbered by the input's position
/// in the key's input log (a restated card by the rewrite's row of it).
#[derive(Debug)]
pub struct AccountCards;

impl Projection for AccountCards {
    const NAME: &'static str = "AccountCards";

    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().rewrites::<Account>().writes::<AccountCard>();
    }
}

fn card(event: &AccountEvent, position: u64) -> Option<CardEvent> {
    let balance = event.balance_after()?;
    Some(CardEvent::BalanceChanged {
        balance,
        movements: u32::try_from(position).unwrap_or(u32::MAX),
    })
}

impl Rewrites<Account> for AccountCards {
    /// The card as the movement now reads, or none for a movement that is gone.
    fn rewrite(
        &self,
        input: &Rewritten<'_, Account>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace(AccountCard, input.after.and_then(|event| card(event, input.position)));
        Ok(())
    }
}

impl Projects<Account> for AccountCards {
    const ON: Variants<AccountEvent> = variants![
        AccountEvent::MoneyDeposited,
        AccountEvent::MoneyWithdrawn,
        AccountEvent::TransferDebited,
        AccountEvent::TransferCredited,
        AccountEvent::TransferRefunded,
        AccountEvent::SettlementReceived,
    ];

    fn project(
        &self,
        input: &Input<'_, Account>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(card) = card(input.event, input.position) {
            appends.append(AccountCard, card);
        }
        Ok(())
    }
}

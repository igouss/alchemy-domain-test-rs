use super::{Account, AccountEvent, BalanceCard, BalanceCardEvent};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{Defect, Fold, variants};

/// Appends a new card to an account's `BalanceCard` stream whenever its
/// balance moves: one entry per movement, numbered by the input's position
/// in the key's input log (a restated card by the rewrite's row of it).
#[derive(Debug, Projection)]
#[projection(sources(Account), rewrites(Account), writes(BalanceCard))]
pub struct BalanceCards;

fn card(event: &AccountEvent, position: u64) -> Option<BalanceCardEvent> {
    let balance = event.balance_after()?;
    Some(BalanceCardEvent::BalanceChanged {
        balance,
        movements: u32::try_from(position).unwrap_or(u32::MAX),
    })
}

impl Rewrites<Account> for BalanceCards {
    /// The card as the movement now reads, or none for a movement that is gone.
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Account>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace(
            BalanceCard,
            input.change.after().and_then(|event| card(event, input.position)),
        );
        Ok(())
    }
}

impl Projects<Account> for BalanceCards {
    const ON: Variants<AccountEvent> = variants![
        AccountEvent::MoneyDeposited,
        AccountEvent::MoneyWithdrawn,
        AccountEvent::TransferDebited,
        AccountEvent::TransferCredited,
        AccountEvent::TransferRefunded,
        AccountEvent::SettlementReceived,
    ];

    fn project(
        &mut self,
        input: &Fold<'_, Account>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(card) = card(input.event, input.position) {
            appends.append(BalanceCard, card);
        }
        Ok(())
    }
}

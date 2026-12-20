use super::{AccountCard, AccountEvent, AccountSummary, CardEvent, Summary};
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Defect, Fold, variants};

/// Appends a new card whenever an account's summary changes: each input
/// arrives with the summary's state after it. A rewrite that changed what
/// the summary read appends the card again as the summary now reads, or
/// removes it once there is no owner to show.
#[derive(Debug, Projection)]
#[projection(
    sources(Emitted<AccountSummary>),
    rewrites(Emitted<AccountSummary>),
    writes(AccountCard)
)]
pub struct AccountCards;

fn card(summary: &Summary) -> Option<CardEvent> {
    let customer_id = summary.customer_id.clone()?;
    let owner = summary.owner.clone().filter(|owner| !owner.as_str().is_empty())?;
    Some(CardEvent::CardChanged {
        customer_id,
        owner,
        balance: summary.balance,
        frozen: summary.frozen,
    })
}

impl Projects<Emitted<AccountSummary>> for AccountCards {
    const ON: Variants<AccountEvent> = variants![
        AccountEvent::MoneyDeposited,
        AccountEvent::MoneyWithdrawn,
        AccountEvent::TransferDebited,
        AccountEvent::TransferCredited,
        AccountEvent::TransferRefunded,
        AccountEvent::SettlementReceived,
        AccountEvent::AccountFrozen,
    ];

    fn project(
        &mut self,
        input: &Fold<'_, Emitted<AccountSummary>>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(card) = card(input.state) {
            appends.append(AccountCard, card);
        }
        Ok(())
    }
}

impl Rewrites<Emitted<AccountSummary>> for AccountCards {
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Emitted<AccountSummary>>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace(AccountCard, input.change.state().and_then(card));
        Ok(())
    }
}

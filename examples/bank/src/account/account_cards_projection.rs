use super::{AccountCard, AccountEvent, AccountSummary, CardEvent, Summary};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};

/// Appends a new card whenever an account's summary changes: each input
/// arrives with the summary's state after it. A rewrite that changed what
/// the summary read appends the card again as the summary now reads, or
/// removes it once there is no owner to show.
#[derive(Debug)]
pub struct AccountCards;

impl Projection for AccountCards {
    const NAME: &'static str = "AccountCards";

    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Emitted<AccountSummary>>()
            .rewrites::<Emitted<AccountSummary>>()
            .writes::<AccountCard>();
    }
}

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
        &self,
        input: &Input<'_, Emitted<AccountSummary>>,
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
        &self,
        input: &Rewritten<'_, Emitted<AccountSummary>>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace(AccountCard, input.state.and_then(card));
        Ok(())
    }
}

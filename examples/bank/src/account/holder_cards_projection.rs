use super::{AccountHolder, HolderCard, HolderCardEvent};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};

/// Appends a card whenever an account's balance moves, with its holder as
/// `AccountHolder` reads it then. A rewrite that changes what the holder
/// read (a name forgotten) appends the card again as it now reads, or
/// removes it once there is no name to show.
#[derive(Debug, Default)]
pub struct HolderCards;

impl Projection for HolderCards {
    const NAME: &'static str = "HolderCards";

    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Emitted<AccountHolder>>()
            .rewrites::<Emitted<AccountHolder>>()
            .writes::<HolderCard>();
    }
}

fn card(holder: &super::Holder) -> Option<HolderCardEvent> {
    let owner = holder
        .owner
        .clone()
        .filter(|owner| !owner.as_str().is_empty())?;
    Some(HolderCardEvent::CardChanged {
        owner,
        balance: holder.balance,
    })
}

impl Projects<Emitted<AccountHolder>> for HolderCards {
    fn project(
        &self,
        input: &Input<'_, Emitted<AccountHolder>>,
        appends: &mut StreamWrites,
    ) -> Result<(), Defect> {
        if let Some(card) = card(input.state) {
            appends.append::<HolderCard>(card);
        }
        Ok(())
    }
}

impl Rewrites<Emitted<AccountHolder>> for HolderCards {
    fn rewrite(
        &self,
        input: &Rewritten<'_, Emitted<AccountHolder>>,
        entries: &mut StreamWrites,
    ) -> Result<(), Defect> {
        entries.replace::<HolderCard>(input.state.and_then(card));
        Ok(())
    }
}

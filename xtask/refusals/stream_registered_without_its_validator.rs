//! A stream that guards its reads, registered without what judges them.
use alchemy_domain_test::Model;
use alchemy_domain_test::stream::Stream;
use bank_domain::{Account, CardEvent, CurrentActor, NotOwner};

#[derive(Debug, Stream)]
#[stream(event = CardEvent, context = CurrentActor, rejection = NotOwner)]
struct Cards;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).stream(Cards);
}

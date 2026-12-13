//! Vault.test.ts's model: customers with a sealed name, the card a
//! customer's page shows, and the query that opens the name.

use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Exit, Fold, Folds, Handles, Message, Model, Str, View,
};
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct CustomerState {
    pub name: Option<Sealed<Str>>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum CustomerEvent {
    Registered { name: Sealed<Str> },
    Renamed { name: Sealed<Str> },
}

#[derive(Debug, Block)]
pub(super) struct Customer;

impl Aggregate for Customer {
    type State = CustomerState;
    type Event = CustomerEvent;
    type Commands = (Register, Rename);
    fn evolve(_: CustomerState, event: &CustomerEvent, _: &Envelope<'_>) -> CustomerState {
        match event {
            CustomerEvent::Registered { name } | CustomerEvent::Renamed { name } => {
                CustomerState { name: Some(name.clone()) }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Register {
    pub id: Str,
    pub name: Sealed<Str>,
}

impl Handles<Register> for Customer {
    fn target(command: &Register) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &CustomerState,
        command: &Register,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Infallible> {
        Ok(vec![CustomerEvent::Registered { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Register) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Rename {
    pub id: Str,
    pub name: Sealed<Str>,
}

impl Handles<Rename> for Customer {
    fn target(command: &Rename) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &CustomerState,
        command: &Rename,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Infallible> {
        Ok(vec![CustomerEvent::Renamed { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Rename) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(super) struct CardState {
    pub name: Option<Sealed<Str>>,
    pub renames: u32,
}

/// What a customer's page shows: the name, still sealed.
#[derive(Debug, View)]
#[view(state = CardState, sources(Customer))]
pub(super) struct Card;

impl Folds<Customer> for Card {
    fn fold(card: CardState, fold: &Fold<'_, Customer>) -> CardState {
        match fold.event {
            CustomerEvent::Registered { name } => CardState { name: Some(name.clone()), ..card },
            CustomerEvent::Renamed { name } => {
                CardState { name: Some(name.clone()), renames: card.renames + 1 }
            }
        }
    }
}

/// Whose name to read.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Whose {
    pub id: Str,
}

/// A customer's name: `None` when they have none, and once their key is
/// shredded.
#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct Named {
    pub name: Option<Str>,
}

/// A customer's name, opened where it is served.
#[derive(Debug, Query)]
#[query(input = Whose, output = Named)]
pub(super) struct WhoIs;

impl Answers<WhoIs> for WhoIs {
    fn answer(&self, input: &Whose, ask: &Ask<'_>) -> Exit<Named, Infallible> {
        let customer = ask.world().state(&Customer::at(&input.id));
        Exit::Success(Named { name: customer.name.and_then(|name| ask.open(&name)) })
    }
}

pub(super) fn customers() -> Model {
    Model::builder("People")
        .aggregate(Customer)
        .view(Card)
        .query(WhoIs, |_| WhoIs)
        .build()
        .expect("the people model is well defined")
}

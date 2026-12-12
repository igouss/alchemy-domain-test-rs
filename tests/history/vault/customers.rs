//! Vault.test.ts's model: customers with a sealed name, the card a
//! customer's page shows, and the query that opens the name.

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct CustomerState {
    pub name: Option<Sealed<Str>>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum CustomerEvent {
    Registered { name: Sealed<Str> },
    Renamed { name: Sealed<Str> },
}

#[derive(Debug)]
pub struct Customer;

impl Aggregate for Customer {
    const NAME: &'static str = "Customer";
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

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Register {
    pub id: Str,
    pub name: Sealed<Str>,
}

impl Command for Register {
    const NAME: &'static str = "Register";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Register> for Customer {
    fn target(command: &Register) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &CustomerState,
        command: &Register,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Never> {
        Ok(vec![CustomerEvent::Registered { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Register) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Rename {
    pub id: Str,
    pub name: Sealed<Str>,
}

impl Command for Rename {
    const NAME: &'static str = "Rename";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<Rename> for Customer {
    fn target(command: &Rename) -> String {
        command.id.to_string()
    }
    fn decide(
        _: &CustomerState,
        command: &Rename,
        _: &Cx<'_>,
    ) -> Result<Vec<CustomerEvent>, Never> {
        Ok(vec![CustomerEvent::Renamed { name: command.name.clone() }])
    }
    fn reply(_: &CustomerState, _: &Rename) {}
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct CardState {
    pub name: Option<Sealed<Str>>,
    pub renames: u32,
}

/// What a customer's page shows: the name, still sealed.
#[derive(Debug)]
pub struct Card;

impl View for Card {
    const NAME: &'static str = "Card";
    type State = CardState;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Customer>();
    }
}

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
pub struct Whose {
    pub id: Str,
}

/// A customer's name: `None` when they have none, and once their key is
/// shredded.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Named {
    pub name: Option<Str>,
}

/// A customer's name, opened where it is served.
#[derive(Debug)]
pub struct WhoIs;

impl Query for WhoIs {
    const NAME: &'static str = "WhoIs";
    type Input = Whose;
    type Output = Named;
    type Rejection = Never;
    type Context = ();
}

impl Answers<WhoIs> for WhoIs {
    fn answer(&self, input: &Whose, ask: &Ask<'_>) -> Exit<Named, Never> {
        let customer = ask.world().state(&Customer::at(&input.id));
        Exit::Success(Named { name: customer.name.and_then(|name| ask.open(&name)) })
    }
}

pub fn customers() -> Model {
    Model::builder("People")
        .aggregate(Customer)
        .view(Card)
        .query(WhoIs, |_| WhoIs)
        .build()
        .expect("the people model is well defined")
}

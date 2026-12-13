//! A rule over a state that is an enum: locked as one formula per variant.

use super::{HEADER, lock_file, passes, read};
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::verify::LockMode;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Int, Invariant, Message, Model,
    Symbolic, Verify, act, rule, story,
};

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
enum Ticket {
    #[default]
    Open,
    Sold {
        price: Int,
    },
    Refunded {
        price: Int,
    },
}

#[derive(Block)]
struct Tickets;
impl Aggregate for Tickets {
    type State = Ticket;
    type Event = Int;
    type Commands = Sell;
    fn evolve(state: Ticket, price: &Int, _: &Envelope<'_>) -> Ticket {
        match state {
            Ticket::Open => Ticket::Sold { price: *price },
            other => other,
        }
    }
    fn invariants() -> Vec<Invariant<Ticket>> {
        vec![Invariant::new(
            "PricedOnceSold",
            rule!(|ticket| match ticket {
                Ticket::Open => true,
                Ticket::Sold { price } | Ticket::Refunded { price } => *price > 0,
            }),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
struct Sell {
    price: Int,
}

impl Handles<Sell> for Tickets {
    fn target(_: &Sell) -> String {
        "t-1".to_string()
    }
    fn decide(state: &Ticket, sell: &Sell, _: &Cx<'_>) -> Result<Vec<Int>, &'static str> {
        match state {
            Ticket::Open if sell.price > 0 => Ok(vec![sell.price]),
            Ticket::Open => Err("a ticket costs something"),
            _ => Err("already sold"),
        }
    }
    fn reply(_: &Ticket, _: &Sell) {}
}

#[test]
#[story]
fn an_invariant_over_an_enum_state_is_locked_once_per_variant() {
    let file = lock_file("shapes");
    let model = Model::builder("Sales").aggregate(Tickets).build().unwrap();
    passes(
        Verify::new(&InMemory::new(model))
            .commands([act(Sell { price: 5 })])
            .walks(2, 3)
            .prove(Prove::new(Tickets))
            .lock(&file)
            .lock_mode(LockMode::Check)
            .run(),
    );
    assert_eq!(
        read(&file).unwrap(),
        format!(
            "{}rule Tickets.PricedOnceSold invariant
  |ticket| match ticket
  {{
      Ticket::Open => true, Ticket::Sold {{ price }} | Ticket::Refunded {{ price }}
      => *price > 0,
  }}
means
  shape 0
  holds true
  shape 1
  var int state.Sold.price
  holds (and (bvslt #x0000000000000000 state.Sold.price))
  shape 2
  var int state.Refunded.price
  holds (and (bvslt #x0000000000000000 state.Refunded.price))
end
",
            HEADER.replace("model Gauges", "model Sales")
        )
    );
}

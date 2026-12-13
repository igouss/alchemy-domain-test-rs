//! Verdicts on ordinary Rust: `accepted` and a violated transition, a rule
//! over a `Vec` (`Bounded`), and a `match` on an enum state.

use alchemy_domain_test::aggregate::Transition;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::prove::Verdict;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Int, Invariant, Message, Symbolic, rule,
};
use std::convert::Infallible;

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct Counter {
    pub(crate) value: Int,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum CounterEvent {
    Set { value: Int },
}

#[derive(Block)]
pub(crate) struct Count;

impl Aggregate for Count {
    type State = Counter;
    type Event = CounterEvent;
    type Commands = (Increment, Reset, Repair);
    fn evolve(_: Counter, event: &CounterEvent, _: &Envelope<'_>) -> Counter {
        let CounterEvent::Set { value } = event;
        Counter { value: *value }
    }
    fn invariants() -> Vec<Invariant<Counter>> {
        vec![Invariant::new("NonNegative", rule!(|c| c.value >= 0))]
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "NeverDecreases",
            rule!(|step| step.after().value >= step.before().value),
        )]
    }
}

/// Adds a positive step, up to a cap.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Increment {
    pub(crate) by: Int,
}

impl Handles<Increment> for Count {
    fn target(_: &Increment) -> String {
        "one".to_string()
    }
    fn decide(
        state: &Counter,
        command: &Increment,
        _: &Cx<'_>,
    ) -> Result<Vec<CounterEvent>, &'static str> {
        if command.by <= 0 || command.by > 1_000 || state.value > 1_000_000 {
            return Err("out of range");
        }
        Ok(vec![CounterEvent::Set { value: state.value + command.by }])
    }
    fn reply(_: &<Count as Aggregate>::State, _: &Increment) {}
}

/// Resets to zero: breaks `NeverDecreases`.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
pub(crate) struct Reset;

impl Handles<Reset> for Count {
    fn target(_: &Reset) -> String {
        "one".to_string()
    }
    fn decide(_: &Counter, _: &Reset, _: &Cx<'_>) -> Result<Vec<CounterEvent>, Infallible> {
        Ok(vec![CounterEvent::Set { value: Int::ZERO }])
    }
    fn reply(_: &<Count as Aggregate>::State, _: &Reset) {}
}

/// Only acts on a negative counter, which `NonNegative` rules out: never accepted.
#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Repair;

impl Handles<Repair> for Count {
    fn target(_: &Repair) -> String {
        "one".to_string()
    }
    fn decide(state: &Counter, _: &Repair, _: &Cx<'_>) -> Result<Vec<CounterEvent>, &'static str> {
        if state.value < 0 {
            Ok(vec![CounterEvent::Set { value: Int::ZERO }])
        } else {
            Err("nothing to repair")
        }
    }
    fn reply(_: &<Count as Aggregate>::State, _: &Repair) {}
}

#[test]
fn an_increment_is_proved_a_reset_breaks_a_transition_and_a_repair_is_never_accepted() {
    let report = Prove::new(Count).run();
    for rule in ["NonNegative", "NeverDecreases"] {
        assert!(report.verdict(rule, "Increment").unwrap().is_proved(), "{rule}");
    }
    assert!(report.command("Increment").unwrap().dies.is_none(), "the cap keeps the sum in range");
    let Verdict::Violated(c) = report.verdict("NeverDecreases", "Reset").unwrap() else {
        panic!("Reset decreases")
    };
    assert_eq!(c.after, "Counter { value: 0 }", "{c:?}");
    assert_eq!(report.command("Reset").unwrap().accepted, Some(true));
    assert_eq!(report.command("Repair").unwrap().accepted, Some(false));
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub(crate) struct Line {
    pub(crate) price: Int,
    pub(crate) quantity: Int,
}

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) struct CartState {
    pub(crate) lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum CartEvent {
    Added(Line),
}

const LIMIT: i64 = 10_000;

/// A helper, as domain code has them: an iterator with closures.
fn total(lines: &[Line]) -> Int {
    lines.iter().map(|line| line.price * line.quantity).sum()
}

#[derive(Block)]
pub(crate) struct Cart;

impl Aggregate for Cart {
    type State = CartState;
    type Event = CartEvent;
    type Commands = AddLine;
    fn evolve(mut state: CartState, event: &CartEvent, _: &Envelope<'_>) -> CartState {
        let CartEvent::Added(line) = event;
        state.lines.push(line.clone());
        state
    }
    fn invariants() -> Vec<Invariant<CartState>> {
        vec![
            Invariant::new(
                "PositiveLines",
                rule!(|cart| {
                    cart.lines.iter().all(|l| {
                        l.price > 0 && l.quantity > 0 && l.price <= LIMIT && l.quantity <= LIMIT
                    })
                }),
            ),
            Invariant::new("WithinLimit", rule!(|cart| total(&cart.lines) <= LIMIT)),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct AddLine {
    pub(crate) price: Int,
    pub(crate) quantity: Int,
}

impl Handles<AddLine> for Cart {
    fn target(_: &AddLine) -> String {
        "one".to_string()
    }
    fn decide(
        state: &CartState,
        command: &AddLine,
        _: &Cx<'_>,
    ) -> Result<Vec<CartEvent>, &'static str> {
        let valid = |n: Int| n > 0 && n <= LIMIT;
        if !valid(command.price) || !valid(command.quantity) {
            return Err("invalid line");
        }
        let line = Line { price: command.price, quantity: command.quantity };
        if total(&state.lines) + line.price * line.quantity > LIMIT {
            return Err("over the limit");
        }
        Ok(vec![CartEvent::Added(line)])
    }
    fn reply(_: &<Cart as Aggregate>::State, _: &AddLine) {}
}

#[test]
fn a_rule_over_a_vec_is_bounded() {
    let report = Prove::new(Cart).vec_bound(2).run();
    for rule in ["WithinLimit", "PositiveLines"] {
        let Verdict::Bounded(reason) = report.verdict(rule, "AddLine").unwrap() else {
            panic!("{report}")
        };
        assert_eq!(reason, "no list of up to 2 items breaks it", "{rule}");
    }
    assert!(report.command("AddLine").unwrap().dies.is_none());
}

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub(crate) enum Order {
    #[default]
    Draft,
    Placed {
        total: Int,
    },
    Shipped {
        total: Int,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum OrderEvent {
    Placed { total: Int },
    Shipped,
}

#[derive(Block)]
pub(crate) struct Orders;

impl Aggregate for Orders {
    type State = Order;
    type Event = OrderEvent;
    type Commands = (Place, Ship);
    fn evolve(state: Order, event: &OrderEvent, _: &Envelope<'_>) -> Order {
        match (state, event) {
            (Order::Draft, OrderEvent::Placed { total }) => Order::Placed { total: *total },
            (Order::Placed { total }, OrderEvent::Shipped) => Order::Shipped { total },
            (state, _) => state,
        }
    }
    fn invariants() -> Vec<Invariant<Order>> {
        vec![Invariant::new(
            "PaidOrdersCostSomething",
            rule!(|order| match order {
                Order::Draft => true,
                Order::Placed { total } | Order::Shipped { total } => *total > 0,
            }),
        )]
    }
    fn transitions() -> Vec<Transition<Self>> {
        vec![Transition::new(
            "ShippedStaysShipped",
            rule!(|step| {
                !matches!(step.before(), Order::Shipped { .. })
                    || matches!(step.after(), Order::Shipped { .. })
            }),
        )]
    }
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Place {
    pub(crate) total: Int,
}

impl Handles<Place> for Orders {
    fn target(_: &Place) -> String {
        "one".to_string()
    }
    fn decide(state: &Order, command: &Place, _: &Cx<'_>) -> Result<Vec<OrderEvent>, &'static str> {
        match state {
            Order::Draft if command.total > 0 => {
                Ok(vec![OrderEvent::Placed { total: command.total }])
            }
            Order::Draft => Err("an order costs something"),
            _ => Err("already placed"),
        }
    }
    fn reply(_: &<Orders as Aggregate>::State, _: &Place) {}
}

#[derive(Clone, Debug, PartialEq, Symbolic, Message, Command)]
#[command(rejection = &'static str)]
pub(crate) struct Ship;

impl Handles<Ship> for Orders {
    fn target(_: &Ship) -> String {
        "one".to_string()
    }
    fn decide(state: &Order, _: &Ship, _: &Cx<'_>) -> Result<Vec<OrderEvent>, &'static str> {
        if let Order::Placed { .. } = state {
            Ok(vec![OrderEvent::Shipped])
        } else {
            Err("not placed")
        }
    }
    fn reply(_: &<Orders as Aggregate>::State, _: &Ship) {}
}

#[test]
fn a_match_on_an_enum_state_is_proved() {
    let report = Prove::new(Orders).run();
    assert!(report.proved(), "{report}");
}

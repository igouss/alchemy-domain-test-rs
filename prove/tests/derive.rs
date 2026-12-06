//! `#[derive(Symbolic)]` on what domain types are: structs (named, tuple,
//! unit), enums, generics with a `where` clause, raw identifiers, doc
//! comments, a field kept in a range and a field a proof does not vary.

use alchemy_domain_prove::Prove;

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::Verdict;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct Pair<T>
where
    T: Clone,
{
    pub left: T,
    pub right: T,
}

/// A level from 1 to 9, in its second field.
#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct Wrapped(pub Int, #[symbolic(range = 1..10)] pub Int);

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub struct Marker;

#[derive(Clone, Debug, Default, PartialEq, Symbolic, Message)]
pub enum Gadget {
    #[default]
    Off,
    /// On, at a level.
    On {
        level: Int,
        /// Not varied: always empty in a proof.
        #[symbolic(default)]
        label: String,
        pair: Pair<Int>,
        #[symbolic(default)]
        seen: BTreeMap<u8, Vec<u8>>,
    },
    Wrapped(Wrapped, Marker),
    Raw {
        r#type: Int,
    },
}

#[derive(Debug)]
pub struct Gadgets;
impl Aggregate for Gadgets {
    const NAME: &'static str = "Gadgets";
    type State = Gadget;
    type Event = Gadget;
    type Commands = (Wrap, WrapAny, TurnOn);
    fn evolve(_: Gadget, event: &Gadget, _: &Envelope<'_>) -> Gadget {
        event.clone()
    }
    fn invariants() -> Vec<Invariant<Gadget>> {
        vec![Invariant::new("Levels", |gadget| match gadget {
            Gadget::On { label, seen, .. } => label.is_empty() && seen.is_empty(),
            Gadget::Wrapped(Wrapped(_, level), Marker) => *level >= 1 && *level <= 9,
            Gadget::Off | Gadget::Raw { .. } => true,
        })]
    }
}

macro_rules! command {
    ($command:ty) => {
        impl Command for $command {
            const NAME: &'static str = stringify!($command);
            type Rejection = &'static str;
            type Reply = ();
        }
    };
}

/// Wraps a level the range keeps in 1..10: `Levels` is proved.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct Wrap {
    pub wrapped: Wrapped,
}
command!(Wrap);
impl Handles<Wrap> for Gadgets {
    fn target(_: &Wrap) -> String {
        "g".to_string()
    }
    fn decide(_: &Gadget, c: &Wrap, _: &Cx<'_>) -> Result<Vec<Gadget>, &'static str> {
        Ok(vec![Gadget::Wrapped(c.wrapped.clone(), Marker)])
    }
    fn reply(_: &Gadget, _: &Wrap) {}
}

/// Wraps any level: `Levels` is violated.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct WrapAny {
    pub level: Int,
}
command!(WrapAny);
impl Handles<WrapAny> for Gadgets {
    fn target(_: &WrapAny) -> String {
        "g".to_string()
    }
    fn decide(_: &Gadget, c: &WrapAny, _: &Cx<'_>) -> Result<Vec<Gadget>, &'static str> {
        Ok(vec![Gadget::Wrapped(Wrapped(Int::ZERO, c.level), Marker)])
    }
    fn reply(_: &Gadget, _: &WrapAny) {}
}

/// Turns any gadget on, with its pair swapped when it is not in order.
#[derive(Clone, Debug, PartialEq, Symbolic, Message)]
pub struct TurnOn {
    pub pair: Pair<Int>,
    pub raw: Option<Int>,
}
command!(TurnOn);
impl Handles<TurnOn> for Gadgets {
    fn target(_: &TurnOn) -> String {
        "g".to_string()
    }
    fn decide(state: &Gadget, c: &TurnOn, _: &Cx<'_>) -> Result<Vec<Gadget>, &'static str> {
        if let Some(r#type) = c.raw {
            return Ok(vec![Gadget::Raw { r#type }]);
        }
        let level = match state {
            Gadget::On { level, .. } => *level,
            _ => Int::ZERO,
        };
        let pair = if c.pair.left <= c.pair.right {
            c.pair.clone()
        } else {
            Pair {
                left: c.pair.right,
                right: c.pair.left,
            }
        };
        Ok(vec![Gadget::On {
            level,
            label: String::new(),
            pair,
            seen: BTreeMap::new(),
        }])
    }
    fn reply(_: &Gadget, _: &TurnOn) {}
}

#[test]
fn the_derive_builds_every_shape_and_keeps_a_range() {
    let proof = Prove::<Gadgets>::new().run();
    assert!(
        proof.verdict("Levels", "Wrap").unwrap().is_proved(),
        "{proof}"
    );
    assert!(
        proof.verdict("Levels", "TurnOn").unwrap().is_proved(),
        "{proof}"
    );
    let Verdict::Violated(c) = proof.verdict("Levels", "WrapAny").unwrap() else {
        panic!("{proof}")
    };
    assert!(c.after.starts_with("Wrapped(Wrapped(0, "), "{c:?}");
    // Each of the 4 shapes of the state was built, and each branch of `decide` taken on it.
    assert_eq!(proof.command("TurnOn").unwrap().paths, 24, "{proof}");
}

#[test]
fn derived_types_are_ordinary_values_outside_a_proof() {
    let concrete = Wrapped(Int::new(3), Int::new(4));
    assert_eq!(format!("{concrete:?}"), "Wrapped(3, 4)");
    assert_eq!(Gadget::default(), Gadget::Off);
}

/// `allowed` is what `fresh` assumes of a value: each field in its range,
/// at its default, and allowed by its own type.
#[test]
fn a_value_is_allowed_when_each_field_is_one_fresh_makes() {
    assert!(Wrapped(Int::new(-5), Int::new(9)).allowed());
    assert!(!Wrapped(Int::new(0), Int::new(10)).allowed());
    assert!(Gadget::Wrapped(Wrapped(Int::new(0), Int::new(1)), Marker).allowed());
    assert!(!Gadget::Wrapped(Wrapped::default(), Marker).allowed());
    let on = |label: &str| Gadget::On {
        level: Int::new(3),
        label: label.into(),
        pair: Pair::default(),
        seen: BTreeMap::new(),
    };
    assert!(on("").allowed());
    assert!(!on("lit").allowed());
    assert!(Gadget::Off.allowed());
}

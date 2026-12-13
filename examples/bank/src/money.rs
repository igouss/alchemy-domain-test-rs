use alchemy_domain_test::story::Literal;
use alchemy_domain_test::vault::Seal;
use alchemy_domain_test::{Int, Message, Symbolic};
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// An amount of money in cents, never less than nothing (upstream's `Cents`,
/// Money.ts): made from a `u32`, so no command carries a negative one, and a
/// proof assumes what a `u32` holds. Balances are `Int`, which the
/// account's rules keep.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Symbolic)]
pub struct Cents(#[symbolic(range = 0..=4_294_967_295)] Int);

impl Cents {
    /// An amount of `cents`: made from a `u32`, so never negative.
    #[must_use]
    pub fn new(cents: u32) -> Cents {
        Cents(Int::new(i64::from(cents)))
    }

    /// The amount as an `Int`, to add to or take from a balance.
    #[must_use]
    pub fn get(self) -> Int {
        self.0
    }
}

/// Written as the number it is, its `Debug`, which a `#[story]` reads
/// back as `Cents` through [`Literal`]; it holds nothing sealed.
impl Message for Cents {
    fn tag(&self) -> &'static str {
        "Cents"
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

/// As the number it is: `500`.
impl fmt::Debug for Cents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

/// In a `#[story]`, `amount: 500`: a negative literal does not compile.
impl Literal<u32> for Cents {
    fn from_literal(cents: u32) -> Cents {
        Cents::new(cents)
    }
}

impl From<Cents> for Int {
    fn from(cents: Cents) -> Int {
        cents.0
    }
}

impl Add<Cents> for Int {
    type Output = Int;
    #[track_caller]
    fn add(self, cents: Cents) -> Int {
        self + cents.0
    }
}

impl AddAssign<Cents> for Int {
    #[track_caller]
    fn add_assign(&mut self, cents: Cents) {
        *self = *self + cents;
    }
}

impl Sub<Cents> for Int {
    type Output = Int;
    #[track_caller]
    fn sub(self, cents: Cents) -> Int {
        self - cents.0
    }
}

impl PartialEq<Int> for Cents {
    #[track_caller]
    fn eq(&self, other: &Int) -> bool {
        self.0 == *other
    }
}

impl PartialOrd<Int> for Cents {
    #[track_caller]
    fn partial_cmp(&self, other: &Int) -> Option<Ordering> {
        self.0.partial_cmp(other)
    }
    #[track_caller]
    fn lt(&self, other: &Int) -> bool {
        self.0 < *other
    }
    #[track_caller]
    fn le(&self, other: &Int) -> bool {
        self.0 <= *other
    }
    #[track_caller]
    fn gt(&self, other: &Int) -> bool {
        self.0 > *other
    }
    #[track_caller]
    fn ge(&self, other: &Int) -> bool {
        self.0 >= *other
    }
}

impl PartialEq<i64> for Cents {
    #[track_caller]
    fn eq(&self, other: &i64) -> bool {
        self.0 == *other
    }
}

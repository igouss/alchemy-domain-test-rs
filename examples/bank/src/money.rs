use alchemy_domain_test::Message;
use alchemy_domain_test::story::Literal;
use std::cmp::Ordering;
use std::ops::{Add, AddAssign, Sub};

/// An amount of money in cents, never less than nothing (upstream's `Cents`,
/// Money.ts): made from a `u32`, so no command carries a negative one.
/// Balances are `i64`, which the account's rules keep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Message)]
#[message(transparent)]
pub struct Cents(u32);

impl Cents {
    /// An amount of `cents`: made from a `u32`, so never negative.
    #[must_use]
    pub fn new(cents: u32) -> Cents {
        Cents(cents)
    }

    /// The amount as an `i64`, to add to or take from a balance.
    #[must_use]
    pub fn get(self) -> i64 {
        i64::from(self.0)
    }
}

/// In a `#[story]`, `amount: 500`: a negative literal does not compile.
impl Literal<u32> for Cents {
    fn from_literal(cents: u32) -> Cents {
        Cents::new(cents)
    }
}

impl From<Cents> for i64 {
    fn from(cents: Cents) -> i64 {
        cents.get()
    }
}

impl Add<Cents> for i64 {
    type Output = i64;
    #[track_caller]
    fn add(self, cents: Cents) -> i64 {
        self + cents.get()
    }
}

impl AddAssign<Cents> for i64 {
    #[track_caller]
    fn add_assign(&mut self, cents: Cents) {
        *self += cents.get();
    }
}

impl Sub<Cents> for i64 {
    type Output = i64;
    #[track_caller]
    fn sub(self, cents: Cents) -> i64 {
        self - cents.get()
    }
}

impl PartialEq<i64> for Cents {
    #[track_caller]
    fn eq(&self, other: &i64) -> bool {
        self.get() == *other
    }
}

impl PartialOrd<i64> for Cents {
    #[track_caller]
    fn partial_cmp(&self, other: &i64) -> Option<Ordering> {
        self.get().partial_cmp(other)
    }
    #[track_caller]
    fn lt(&self, other: &i64) -> bool {
        self.get() < *other
    }
    #[track_caller]
    fn le(&self, other: &i64) -> bool {
        self.get() <= *other
    }
    #[track_caller]
    fn gt(&self, other: &i64) -> bool {
        self.get() > *other
    }
    #[track_caller]
    fn ge(&self, other: &i64) -> bool {
        self.get() >= *other
    }
}

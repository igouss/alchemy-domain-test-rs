//! `Int`: an `i64` that is concrete in stories and symbolic in proofs.

use super::backend::{self, Arith, Compare, Handle, Known};
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::iter::Sum;
use std::ops::{
    Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Rem, RemAssign, Sub, SubAssign,
};
use std::panic::Location;

/// An `i64` whose value is known (in a story, a test, production) or a
/// symbol a proof reasons about. It is `Copy`, compares and computes like an
/// `i64`, and always panics on overflow, in release too (as `i64` does with
/// overflow checks on).
///
/// In a proof a comparison returns a real `bool`: the prover picks a side,
/// and runs the code again for the other side when it is reachable too.
#[derive(Clone, Copy)]
pub struct Int(Repr);

#[derive(Clone, Copy)]
enum Repr {
    Concrete(i64),
    Symbolic(Handle),
}

impl Int {
    pub const ZERO: Int = Int::new(0);
    pub const MAX: Int = Int::new(i64::MAX);
    pub const MIN: Int = Int::new(i64::MIN);

    #[must_use]
    pub const fn new(value: i64) -> Int {
        Int(Repr::Concrete(value))
    }

    /// The value as an `i64`. In a proof, reading a symbolic value out is
    /// not followed: it is reported as not supported.
    ///
    /// # Panics
    /// On a symbolic value.
    #[must_use]
    #[track_caller]
    pub fn get(self) -> i64 {
        match self.0 {
            Repr::Concrete(value) => value,
            Repr::Symbolic(_) => {
                backend::unsupported("a symbolic Int read as an i64", Some(Location::caller()))
            }
        }
    }

    /// The absolute value.
    ///
    /// # Panics
    /// On `Int::MIN`, as `i64::abs` does with overflow checks on.
    #[must_use]
    #[track_caller]
    pub fn abs(self) -> Int {
        if self < 0 { -self } else { self }
    }

    /// A symbolic value, standing for the term `handle` names: what a
    /// [`Backend`](super::backend::Backend) returns.
    #[must_use]
    pub fn from_handle(handle: Handle) -> Int {
        Int(Repr::Symbolic(handle))
    }

    /// The value, or the handle of the term it stands for: what a
    /// [`Backend`](super::backend::Backend) reads an operand with.
    #[must_use]
    pub fn known(self) -> Known<i64> {
        match self.0 {
            Repr::Concrete(value) => Known::Concrete(value),
            Repr::Symbolic(handle) => Known::Symbolic(handle),
        }
    }
}

#[track_caller]
fn arith(a: Int, b: Int, op: Arith) -> Int {
    if let (Repr::Concrete(x), Repr::Concrete(y)) = (a.0, b.0) {
        let (value, message) = match op {
            Arith::Add => (x.checked_add(y), "attempt to add with overflow"),
            Arith::Sub => (x.checked_sub(y), "attempt to subtract with overflow"),
            Arith::Mul => (x.checked_mul(y), "attempt to multiply with overflow"),
            Arith::Div if y == 0 => (None, "attempt to divide by zero"),
            Arith::Div => (x.checked_div(y), "attempt to divide with overflow"),
            Arith::Rem if y == 0 => (
                None,
                "attempt to calculate the remainder with a divisor of zero",
            ),
            Arith::Rem => (
                x.checked_rem(y),
                "attempt to calculate the remainder with overflow",
            ),
        };
        return match value {
            Some(value) => Int::new(value),
            None => panic!("{message}"),
        };
    }
    backend::needed().arith(op, a, b, Location::caller())
}

fn compare(a: Int, b: Int, cmp: Compare, at: &'static Location<'static>) -> bool {
    if let (Repr::Concrete(x), Repr::Concrete(y)) = (a.0, b.0) {
        return match cmp {
            Compare::Eq => x == y,
            Compare::Lt => x < y,
            Compare::Le => x <= y,
        };
    }
    backend::needed().compare(cmp, a, b, at)
}

impl Default for Int {
    fn default() -> Self {
        Int::ZERO
    }
}

macro_rules! from_narrow {
    ($($ty:ty),*) => {$(
        impl From<$ty> for Int {
            fn from(value: $ty) -> Self {
                Int::new(value.into())
            }
        }
    )*};
}
from_narrow!(i64, i32, i16, i8, u32, u16, u8);

// Formatting reaches a value through `core::fmt`, which passes on no caller:
// what is not followed has no line of the domain's code to name.
impl fmt::Debug for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Repr::Concrete(value) => fmt::Debug::fmt(&value, f),
            Repr::Symbolic(_) => backend::unsupported(FORMATTED, None),
        }
    }
}
impl fmt::Display for Int {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Repr::Concrete(value) => fmt::Display::fmt(&value, f),
            Repr::Symbolic(_) => backend::unsupported(FORMATTED, None),
        }
    }
}

const FORMATTED: &str = "a symbolic Int formatted ({:?} or {})";

/// While a proof runs every `Int` hashes alike: equal values must hash
/// alike, and whether two values are equal is decided per path, so a
/// `HashMap` keyed by them compares keys with `==`, which branches. Outside
/// a proof an `Int` hashes by its value.
impl Hash for Int {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if backend::proving() {
            return;
        }
        match self.0 {
            Repr::Concrete(value) => value.hash(state),
            Repr::Symbolic(_) => backend::unsupported("a symbolic Int hashed", None),
        }
    }
}

impl PartialEq for Int {
    #[track_caller]
    fn eq(&self, other: &Int) -> bool {
        compare(*self, *other, Compare::Eq, Location::caller())
    }
}
impl Eq for Int {}
impl PartialEq<i64> for Int {
    #[track_caller]
    fn eq(&self, other: &i64) -> bool {
        compare(*self, Int::new(*other), Compare::Eq, Location::caller())
    }
}
impl PartialEq<Int> for i64 {
    #[track_caller]
    fn eq(&self, other: &Int) -> bool {
        compare(Int::new(*self), *other, Compare::Eq, Location::caller())
    }
}

macro_rules! ordering {
    ($(#[$attr:meta])* $lhs:ty, $rhs:ty) => {
        $(#[$attr])*
        impl PartialOrd<$rhs> for $lhs {
            #[track_caller]
            fn partial_cmp(&self, other: &$rhs) -> Option<Ordering> {
                Some(Int::from(*self).cmp(&Int::from(*other)))
            }
            #[track_caller]
            fn lt(&self, other: &$rhs) -> bool {
                compare(
                    Int::from(*self),
                    Int::from(*other),
                    Compare::Lt,
                    Location::caller(),
                )
            }
            #[track_caller]
            fn le(&self, other: &$rhs) -> bool {
                compare(
                    Int::from(*self),
                    Int::from(*other),
                    Compare::Le,
                    Location::caller(),
                )
            }
            #[track_caller]
            fn gt(&self, other: &$rhs) -> bool {
                compare(
                    Int::from(*other),
                    Int::from(*self),
                    Compare::Lt,
                    Location::caller(),
                )
            }
            #[track_caller]
            fn ge(&self, other: &$rhs) -> bool {
                compare(
                    Int::from(*other),
                    Int::from(*self),
                    Compare::Le,
                    Location::caller(),
                )
            }
        }
    };
}
ordering!(
    #[expect(
        clippy::non_canonical_partial_ord_impl,
        reason = "the same body as Int's comparisons with i64, which this macro writes for all three"
    )]
    Int,
    Int
);
ordering!(Int, i64);
ordering!(i64, Int);

impl Ord for Int {
    #[track_caller]
    fn cmp(&self, other: &Int) -> Ordering {
        let at = Location::caller();
        if compare(*self, *other, Compare::Lt, at) {
            Ordering::Less
        } else if compare(*self, *other, Compare::Eq, at) {
            Ordering::Equal
        } else {
            Ordering::Greater
        }
    }
}

macro_rules! arithmetic {
    ($trait:ident, $method:ident, $assign:ident, $assign_method:ident, $op:expr) => {
        impl $trait<Int> for Int {
            type Output = Int;
            #[track_caller]
            fn $method(self, rhs: Int) -> Int {
                arith(self, rhs, $op)
            }
        }
        impl $trait<i64> for Int {
            type Output = Int;
            #[track_caller]
            fn $method(self, rhs: i64) -> Int {
                arith(self, Int::new(rhs), $op)
            }
        }
        impl $trait<Int> for i64 {
            type Output = Int;
            #[track_caller]
            fn $method(self, rhs: Int) -> Int {
                arith(Int::new(self), rhs, $op)
            }
        }
        impl $assign<Int> for Int {
            #[track_caller]
            fn $assign_method(&mut self, rhs: Int) {
                *self = arith(*self, rhs, $op);
            }
        }
        impl $assign<i64> for Int {
            #[track_caller]
            fn $assign_method(&mut self, rhs: i64) {
                *self = arith(*self, Int::new(rhs), $op);
            }
        }
    };
}
arithmetic!(Add, add, AddAssign, add_assign, Arith::Add);
arithmetic!(Sub, sub, SubAssign, sub_assign, Arith::Sub);
arithmetic!(Mul, mul, MulAssign, mul_assign, Arith::Mul);
arithmetic!(Div, div, DivAssign, div_assign, Arith::Div);
arithmetic!(Rem, rem, RemAssign, rem_assign, Arith::Rem);

impl Neg for Int {
    type Output = Int;
    #[track_caller]
    fn neg(self) -> Int {
        match self.0 {
            Repr::Concrete(value) => match value.checked_neg() {
                Some(value) => Int::new(value),
                None => panic!("attempt to negate with overflow"),
            },
            Repr::Symbolic(_) => backend::needed().neg(self, Location::caller()),
        }
    }
}

impl Sum for Int {
    #[track_caller]
    fn sum<I: Iterator<Item = Int>>(iter: I) -> Int {
        iter.fold(Int::ZERO, |a, b| arith(a, b, Arith::Add))
    }
}
impl<'a> Sum<&'a Int> for Int {
    #[track_caller]
    fn sum<I: Iterator<Item = &'a Int>>(iter: I) -> Int {
        iter.fold(Int::ZERO, |a, b| arith(a, *b, Arith::Add))
    }
}

impl crate::message::Message for Int {
    fn tag(&self) -> &'static str {
        "Int"
    }
    fn seal(&mut self, _: &mut crate::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Int;

    #[test]
    fn computes_and_compares_like_i64() {
        let a = Int::new(7);
        assert_eq!(a + 3, 10);
        assert_eq!(a - Int::new(10), -3);
        assert_eq!(a * 2 / 7 % 3, 2);
        assert!(a > 6);
        assert!(a >= 7);
        assert!(a < 8);
        assert!(6 < a);
        assert_eq!((-a).abs(), a);
        assert_eq!([a, Int::new(1)].iter().sum::<Int>(), 8);
        assert_eq!(format!("{a:?} {a}"), "7 7");
        assert_eq!(a.max(Int::new(9)), 9);
    }

    #[test]
    #[should_panic(expected = "attempt to add with overflow")]
    fn overflow_panics_in_release_too() {
        let _ = Int::MAX + 1;
    }

    #[test]
    #[should_panic(expected = "Int::fresh is for proofs")]
    fn fresh_needs_a_proof() {
        let _ = <Int as crate::symbolic::Symbolic>::fresh("x");
    }
}

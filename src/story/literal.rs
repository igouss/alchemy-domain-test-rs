//! [`#[story]`](macro@story), and what a literal it rewrites becomes: the type its
//! place declares, through [`Literal`].

use crate::Timestamp;
use crate::block::Name;
use crate::telemetry::AttributeValue;
use crate::{Defect, Redacted};
use crate::{Int, Str};
use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

/// `#[story]`: inside the item it is on, a literal written where its place
/// declares its type is written as that type, so a story writes
/// `DepositMoney { account_id: "a-1", amount: 100 }` where a `Str` and an
/// `Int` are expected. Feature `derive` (on by default).
///
/// A place declares its type in a struct literal's field (a struct's or an
/// enum variant's) and in an argument of a tuple struct's or a tuple
/// variant's constructor (`Some("sam")`, `CurrentActor::Customer("sam")`);
/// and inside one, in each element of an array, a tuple, a `vec![..]`, a
/// parenthesised value or a reference. An unsuffixed integer, float or
/// string literal there, with its minus, becomes that type through
/// [`Literal`], and an error about
/// it points at the literal. Everything else is left as written: function and
/// method arguments (`Account::at("a-1")`), suffixed literals (`5_u8`),
/// patterns, const contexts, and macros other than `std`'s `vec!` and
/// `assert!` families, whose arguments are code like any other.
///
/// It only rewrites: a test is `#[test] #[story]`. It goes on a fn, an impl
/// or an inline module, and in a doc test on its `main`:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// # use alchemy_domain_test::DefinitionError;
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///      Story::new()
///          .given(&Account::at("a-1"), [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
///          .provide(CurrentActor::Customer("sam"))
///          .when(DepositMoney { account_id: "a-1", amount: 100 })
///          .then(&Account::at("a-1"), [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///          .replied(Balance { balance: 100 })
///          .check_on(&InMemory::new(bank()?));
///     Ok(())
/// }
/// ```
///
/// A literal in a pattern stays the literal it is, which an `Int` does not
/// match: compare instead (`deposit.amount == 100`).
///
/// ```compile_fail,E0308
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///      let deposit = DepositMoney { account_id: "a-1", amount: 100 };
///      if let DepositMoney { amount: 100, .. } = deposit {}
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::story;

/// A type a literal `L` in a `#[story]` can be written as: an integer
/// literal as [`Int`], the integer types and a recorded span's
/// [`AttributeValue`]; a float literal as `f32`, `f64` and an
/// `AttributeValue`; a string literal as [`Str`], `String`, `&str` and the
/// other owners of a `str`, a [`Timestamp`] (its RFC 3339 text, as its
/// `Debug` prints it), a [`Defect`] (its message), a block's [`Name`] and an
/// `AttributeValue`; and an array literal as an array or a `Vec`, which
/// `Debug` prints as one, its elements each written as its own place's type.
///
/// The literal is typed as `L`, so its range is checked there: an `Int`
/// takes any `i64`.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Page;
/// # use bank_domain::{AccountEvent, DepositMoney};
/// #[story]
/// fn main() {
///     let deposited = AccountEvent::MoneyDeposited { amount: 5, balance_after: 9_000_000_000 };
///     assert_eq!(deposited.balance_after(), Some(Int::new(9_000_000_000)));
///     let deposit = DepositMoney { account_id: "a-1", amount: 100 };
///     assert_eq!(deposit.account_id, "a-1");
///     let page: Page<String> = Page { entries: ["a-1", "a-2"], cursor: Some("a-2") };
///     assert_eq!(page.entries, vec!["a-1".to_string(), "a-2".to_string()]);
/// }
/// ```
///
/// and no more:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::AccountEvent;
/// #[story]
/// fn main() {
///     let deposited =
///         AccountEvent::MoneyDeposited { amount: 5, balance_after: 99_999_999_999_999_999_999 };
/// }
/// ```
///
/// A domain's own type says what it takes: the bank's `Cents` is a
/// `Literal<u32>`, so a negative amount is not one.
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: -5 };
/// }
/// ```
///
/// An `Int` is not a string:
///
/// ```compile_fail,E0277
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: "100" };
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "a literal `{L}` cannot be a `{Self}`",
    label = "a `{Self}` is expected here",
    note = "in a #[story], a literal is written as the type its place expects, when that type implements `Literal` for it: `Int` and the integer types take an integer, `f32` and `f64` a float, `Str`, `String` and `&str` a string, and arrays and `Vec` an array"
)]
pub trait Literal<L> {
    /// The value of this type that the literal `literal` writes.
    fn from_literal(literal: L) -> Self;
}

impl<T, const N: usize> Literal<[T; N]> for [T; N] {
    fn from_literal(items: [T; N]) -> [T; N] {
        items
    }
}

impl<T, const N: usize> Literal<[T; N]> for Vec<T> {
    fn from_literal(items: [T; N]) -> Vec<T> {
        items.into()
    }
}

impl Literal<i64> for Int {
    fn from_literal(value: i64) -> Int {
        Int::new(value)
    }
}

macro_rules! numbers {
    ($($ty:ty),*) => {$(
        impl Literal<$ty> for $ty {
            fn from_literal(value: $ty) -> $ty {
                value
            }
        }
    )*};
}
numbers!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64);

impl Literal<&'static str> for Str {
    fn from_literal(value: &'static str) -> Str {
        Str::new(value)
    }
}

impl Literal<&'static str> for &str {
    fn from_literal(value: &'static str) -> Self {
        value
    }
}

macro_rules! owners {
    ($($ty:ty),*) => {$(
        impl Literal<&'static str> for $ty {
            fn from_literal(value: &'static str) -> $ty {
                value.into()
            }
        }
    )*};
}
owners!(String, Box<str>, Rc<str>, Arc<str>, Cow<'static, str>);

/// A time, as [`Timestamp::parse`] reads it: `"2026-01-02T09:00:00Z"`, or a date.
///
/// # Panics
/// On text that is not a time, at the literal, naming it.
impl Literal<&'static str> for Timestamp {
    #[track_caller]
    fn from_literal(value: &'static str) -> Timestamp {
        let Some(at) = Timestamp::parse(value) else {
            panic!(
                "{value:?} is not a time: write it in RFC 3339, \"2026-01-02T09:00:00Z\", or as a date, \"2026-01-02\""
            )
        };
        at
    }
}

impl Literal<&'static str> for Defect {
    fn from_literal(value: &'static str) -> Defect {
        Defect::new(value)
    }
}

impl Literal<&'static str> for AttributeValue {
    fn from_literal(value: &'static str) -> AttributeValue {
        AttributeValue::String(value.to_owned())
    }
}

impl Literal<i64> for AttributeValue {
    fn from_literal(value: i64) -> AttributeValue {
        AttributeValue::Int(value)
    }
}

impl Literal<f64> for AttributeValue {
    fn from_literal(value: f64) -> AttributeValue {
        AttributeValue::Float(value)
    }
}

impl Literal<&'static str> for Name {
    fn from_literal(value: &'static str) -> Name {
        Name::of_static(value)
    }
}

/// A redacted value is written as the value it hides.
impl<L, T: Literal<L>> Literal<L> for Redacted<T> {
    fn from_literal(literal: L) -> Redacted<T> {
        Redacted::new(T::from_literal(literal))
    }
}

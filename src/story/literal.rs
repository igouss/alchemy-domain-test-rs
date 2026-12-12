//! What a literal in a [`#[story]`](super::story) becomes: the type its place
//! declares, through the trait for its kind.

use crate::dynamic::Name;
use crate::message::{Defect, Redacted};
use crate::symbolic::{Int, Str};
use crate::telemetry::AttributeValue;
use crate::time::Timestamp;
use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;

/// A type an integer literal in a `#[story]` can be written as: [`Int`],
/// the integer types and a recorded span's [`AttributeValue`].
///
/// The literal is typed as [`Repr`](Self::Repr), so its range is checked
/// there: an `Int` takes any `i64`.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::AccountEvent;
/// #[story]
/// fn main() {
///     let deposited = AccountEvent::MoneyDeposited { amount: 5, balance_after: 9_000_000_000 };
///     assert_eq!(deposited.balance_after(), Some(Int::new(9_000_000_000)));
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
/// A domain's own type says what it takes: the bank's `Cents` is a `u32`,
/// so a negative amount is not one.
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: -5 };
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "an integer literal cannot be a `{Self}`",
    label = "a `{Self}` is expected here",
    note = "in a #[story], an integer literal is written as the type its place expects, when that type implements `IntLiteral`: `Int` and the integer types do"
)]
pub trait IntLiteral {
    /// The type the literal is typed as.
    type Repr;
    /// The value of this type that the integer literal `value` writes.
    fn from_literal(value: Self::Repr) -> Self;
}

/// A type a float literal in a `#[story]` can be written as: `f32`, `f64`
/// and a recorded span's [`AttributeValue`].
#[diagnostic::on_unimplemented(
    message = "a float literal cannot be a `{Self}`",
    label = "a `{Self}` is expected here",
    note = "in a #[story], a float literal is written as the type its place expects, when that type implements `FloatLiteral`: `f32` and `f64` do"
)]
pub trait FloatLiteral {
    /// The type the literal is typed as.
    type Repr;
    /// The value of this type that the float literal `value` writes.
    fn from_literal(value: Self::Repr) -> Self;
}

/// A type a string literal in a `#[story]` can be written as: [`Str`],
/// `String`, `&str` and the other owners of a `str`, a [`Timestamp`] (its
/// RFC 3339 text, as its `Debug` prints it), a [`Defect`] (its message), a
/// block's [`Name`] and a recorded span's [`AttributeValue`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: 100 };
///     assert_eq!(deposit.account_id, "a-1");
/// }
/// ```
///
/// An `Int` is not one:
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
    message = "a string literal cannot be a `{Self}`",
    label = "a `{Self}` is expected here",
    note = "in a #[story], a string literal is written as the type its place expects, when that type implements `StrLiteral`: `Str`, `String` and `&str` do"
)]
pub trait StrLiteral {
    /// The value of this type that the string literal `value` writes.
    fn from_literal(value: &'static str) -> Self;
}

/// A type an array literal in a `#[story]` can be written as: an array, and
/// a `Vec`, which `Debug` prints as one. Its elements are values of their
/// own places, each written as its type.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Page;
/// #[story]
/// fn main() {
///     let page: Page<String> = Page { entries: ["a-1", "a-2"], cursor: Some("a-2") };
///     assert_eq!(page.entries, vec!["a-1".to_string(), "a-2".to_string()]);
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "an array literal cannot be a `{Self}`",
    label = "a `{Self}` is expected here",
    note = "in a #[story], an array literal is written as the type its place expects, when that type implements `ArrayLiteral`: arrays and `Vec` do"
)]
pub trait ArrayLiteral<T, const N: usize> {
    /// The value of this type that the array literal `items` writes.
    fn from_literal(items: [T; N]) -> Self;
}

impl<T, const N: usize> ArrayLiteral<T, N> for [T; N] {
    fn from_literal(items: [T; N]) -> [T; N] {
        items
    }
}

impl<T, const N: usize> ArrayLiteral<T, N> for Vec<T> {
    fn from_literal(items: [T; N]) -> Vec<T> {
        items.into()
    }
}

impl IntLiteral for Int {
    type Repr = i64;
    fn from_literal(value: i64) -> Int {
        Int::new(value)
    }
}

macro_rules! integers {
    ($($ty:ty),*) => {$(
        impl IntLiteral for $ty {
            type Repr = $ty;
            fn from_literal(value: $ty) -> $ty {
                value
            }
        }
    )*};
}
integers!(i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

impl FloatLiteral for f32 {
    type Repr = f32;
    fn from_literal(value: f32) -> f32 {
        value
    }
}

impl FloatLiteral for f64 {
    type Repr = f64;
    fn from_literal(value: f64) -> f64 {
        value
    }
}

impl StrLiteral for Str {
    fn from_literal(value: &'static str) -> Str {
        Str::new(value)
    }
}

impl StrLiteral for &str {
    fn from_literal(value: &'static str) -> Self {
        value
    }
}

macro_rules! owners {
    ($($ty:ty),*) => {$(
        impl StrLiteral for $ty {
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
impl StrLiteral for Timestamp {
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

impl StrLiteral for Defect {
    fn from_literal(value: &'static str) -> Defect {
        Defect::new(value)
    }
}

impl StrLiteral for AttributeValue {
    fn from_literal(value: &'static str) -> AttributeValue {
        AttributeValue::String(value.to_owned())
    }
}

impl IntLiteral for AttributeValue {
    type Repr = i64;
    fn from_literal(value: i64) -> AttributeValue {
        AttributeValue::Int(value)
    }
}

impl FloatLiteral for AttributeValue {
    type Repr = f64;
    fn from_literal(value: f64) -> AttributeValue {
        AttributeValue::Float(value)
    }
}

impl StrLiteral for Name {
    fn from_literal(value: &'static str) -> Name {
        Name::of_static(value)
    }
}

/// A redacted value is written as the value it hides.
impl<T: IntLiteral> IntLiteral for Redacted<T> {
    type Repr = T::Repr;
    fn from_literal(value: T::Repr) -> Redacted<T> {
        Redacted::new(T::from_literal(value))
    }
}

impl<T: FloatLiteral> FloatLiteral for Redacted<T> {
    type Repr = T::Repr;
    fn from_literal(value: T::Repr) -> Redacted<T> {
        Redacted::new(T::from_literal(value))
    }
}

impl<T: StrLiteral> StrLiteral for Redacted<T> {
    fn from_literal(value: &'static str) -> Redacted<T> {
        Redacted::new(T::from_literal(value))
    }
}

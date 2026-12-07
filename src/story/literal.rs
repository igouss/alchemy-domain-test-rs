//! What a literal in a [`#[story]`](super::story) becomes: the type its place
//! declares, through the trait for its kind.

use crate::dynamic::Name;
use crate::message::{Defect, Redacted};
use crate::symbolic::{Int, Str};
use crate::telemetry::AttributeValue;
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
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: 9_000_000_000 };
///     assert_eq!(deposit.amount, 9_000_000_000);
/// }
/// ```
///
/// and no more:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::DepositMoney;
/// #[story]
/// fn main() {
///     let deposit = DepositMoney { account_id: "a-1", amount: 99_999_999_999_999_999_999 };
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
    fn from_literal(value: Self::Repr) -> Self;
}

/// A type a string literal in a `#[story]` can be written as: [`Str`],
/// `String`, `&str` and the other owners of a `str`, a [`Defect`] (its
/// message), a block's [`Name`] and a recorded span's [`AttributeValue`].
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
    fn from_literal(value: &'static str) -> Self;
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

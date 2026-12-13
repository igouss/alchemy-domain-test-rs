//! Messages: what a step expects of the values a model's blocks exchange
//! ([`Matches`]), and some variants of an event type ([`Variants`]).
//!
//! # Examples
//!
//! A pattern a step can expect in place of a value, and the variants a
//! projection or a rewrite names:
//!
//! ```
//! use alchemy_domain_test::message::{Matches, Variants};
//! use alchemy_domain_test::prelude::*;
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! enum AccountEvent { Opened { owner: String }, Deposited { amount: i64 }, Closed }
//!
//! /// Any deposit, whatever its amount.
//! #[derive(Debug)]
//! struct AnyDeposit;
//!
//! impl Matches<AccountEvent> for AnyDeposit {
//!     fn matches(&self, event: &AccountEvent) -> bool {
//!         matches!(event, AccountEvent::Deposited { .. })
//!     }
//! }
//!
//! assert!(AnyDeposit.matches(&AccountEvent::Deposited { amount: 5 }));
//! assert!(AccountEvent::Closed.matches(&AccountEvent::Closed));
//!
//! const MONEY: Variants<AccountEvent> = variants![AccountEvent::Deposited, AccountEvent::Closed];
//! assert_eq!(MONEY.tags().map(Iterator::collect), Some(vec!["Deposited", "Closed"]));
//! ```

pub(crate) mod exit;
pub(crate) mod redacted;
pub(crate) mod value;
mod variants;

pub use variants::Variants;

use crate::Message;
use crate::dynamic::{Fault, Val};
use std::fmt::{self, Debug};

/// What a step expects of a value: the value itself (every [`Message`]
/// matches what equals it), or a pattern that matches some of its fields.
/// See [the module's example](crate::message#examples).
pub trait Matches<T>: Debug + 'static {
    /// Whether `actual` is what the step expects: equal to it, or matching the pattern.
    fn matches(&self, actual: &T) -> bool;

    /// What a report shows as expected: a pattern's `Debug`, and a value as
    /// code ([`Message::fmt_code`]).
    ///
    /// # Errors
    /// The formatter's.
    fn fmt_expected(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Debug::fmt(self, f)
    }
}

impl<T: Message> Matches<T> for T {
    fn matches(&self, actual: &T) -> bool {
        self == actual
    }
    fn fmt_expected(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_code(f)
    }
}

/// A value a typed block is handed, taken back as its type: the model's
/// checks make each value a block is handed one of its types, so another
/// is a fault of the host.
pub(crate) fn typed<'v, T: 'static>(value: &'v Val, what: &str) -> Result<&'v T, Fault> {
    value.downcast_ref::<T>().ok_or_else(|| {
        Fault::new(format!("{what} is a {}, not a {}", value.tag(), short_type_name::<T>()))
    })
}

pub(crate) fn short_type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    let head = full.split('<').next().unwrap_or(full);
    head.rsplit("::").next().unwrap_or(head)
}

pub(crate) fn short_type_names<T: ?Sized>() -> String {
    let full = std::any::type_name::<T>();
    let mut short = String::new();
    for part in full.split_inclusive(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')) {
        short.push_str(part.rsplit("::").next().unwrap_or(part));
    }
    short
}

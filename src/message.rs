//! Messages: what a step expects of the values a model's blocks exchange
//! ([`Matches`]), and some variants of an event type ([`Variants`]). The
//! values are [`Message`]s; a [`Redacted`](crate::Redacted) one is never
//! printed, and a handler ends with an [`Exit`](crate::Exit), whose `Die`
//! holds a [`Defect`](crate::Defect).

pub(crate) mod exit;
pub(crate) mod redacted;
pub(crate) mod value;
mod variants;

pub use variants::Variants;

use crate::Message;
use crate::dynamic::{Fault, Val};
use std::fmt::Debug;

/// What a step expects of a value: the value itself (every [`Message`]
/// matches what equals it), or a pattern that matches some of its fields.
/// Its `Debug` form is what a report shows as expected.
pub trait Matches<T>: Debug + 'static {
    /// Whether `actual` is what the step expects: equal to it, or matching the pattern.
    fn matches(&self, actual: &T) -> bool;
}

impl<T: Message> Matches<T> for T {
    fn matches(&self, actual: &T) -> bool {
        self == actual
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

/// The last segment of a type's path, without its generics, for a report to name it by.
pub(crate) fn short_type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    let head = full.split('<').next().unwrap_or(full);
    head.rsplit("::").next().unwrap_or(head)
}

/// A type's name with each path in it cut to its last segment: `(Operator, Desk)`.
pub(crate) fn short_type_names<T: ?Sized>() -> String {
    let full = std::any::type_name::<T>();
    let mut short = String::new();
    for part in full.split_inclusive(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')) {
        short.push_str(part.rsplit("::").next().unwrap_or(part));
    }
    short
}

//! Values as a story compares and prints them: with `PartialEq` and `Debug`.

use std::any::Any;
use std::fmt::Debug;

/// Anything a model records, sends or answers with: an event, a command, a
/// rejection, a reply, a state. Implemented for every type that is
/// `Clone + Debug + PartialEq`.
///
/// A story compares messages with `==`, prints them with `{:?}`, and names
/// them by the first word of that: an enum's variant, or a struct's name.
pub trait Message: Clone + Debug + PartialEq + 'static {}
impl<T> Message for T where T: Clone + Debug + PartialEq + 'static {}

/// The rejection of a command that is never refused, and the error of an
/// operation that never fails.
pub use std::convert::Infallible as Never;

/// A value whose type only the step that made it knows: it can still be
/// printed, compared with another, and given back to code that knows the type.
pub(crate) trait Opaque: Debug {
    fn same(&self, other: &dyn Opaque) -> bool;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Debug + PartialEq + 'static> Opaque for T {
    fn same(&self, other: &dyn Opaque) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The last segment of a type's path, without its generics.
pub(crate) fn short_type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    let head = full.split('<').next().unwrap_or(full);
    head.rsplit("::").next().unwrap_or(head)
}

/// A value's tag: the first word of its `Debug` form, or all of it when it
/// starts with none (a string, a tuple).
pub(crate) fn tag_of(value: &dyn Debug) -> String {
    let shown = format!("{value:?}");
    match shown.find(|c: char| !c.is_alphanumeric() && c != '_') {
        Some(0) | None => clip(&shown, 24),
        Some(end) => shown[..end].to_string(),
    }
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

/// A value on one line of a report.
pub(crate) fn brief(value: &dyn Debug) -> String {
    clip(&format!("{value:?}"), 80)
}

pub(crate) fn summarize_all(items: &[String], none: &str) -> String {
    if items.is_empty() {
        none.to_string()
    } else {
        clip(&items.join(", "), 80)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Happened {
        Opened,
        Deposited { amount: i64 },
    }

    #[test]
    fn tags_are_the_first_word() {
        assert_eq!(tag_of(&Happened::Opened), "Opened");
        assert_eq!(tag_of(&Happened::Deposited { amount: 5 }), "Deposited");
        assert_eq!(tag_of(&"paid"), "\"paid\"");
    }

    #[test]
    fn opaque_values_compare_by_type_and_value() {
        let five: &dyn Opaque = &Happened::Deposited { amount: 5 };
        assert!(five.same(&Happened::Deposited { amount: 5 }));
        assert!(!five.same(&Happened::Opened));
        assert!(!five.same(&5_i64));
    }
}

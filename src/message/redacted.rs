use crate::Message;
use crate::vault::Seal;
use std::fmt::Debug;

/// A value a report never prints: its `Debug` form is `<redacted>`, in every
/// message, step list and failure, while a story still compares it by value
/// (an event with the wrong redacted field fails its `then`). Wrap personal
/// or secret fields of events, commands and states in it. A redacted message
/// keeps its tag: a variant's name is not what it holds.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::prelude::*;
///
/// #[derive(Clone, Debug, PartialEq, Message)]
/// struct OpenAccount { owner: String, tax_id: Redacted<String> }
///
/// let open = OpenAccount { owner: "sam".into(), tax_id: Redacted::new("tax-sam".into()) };
/// assert_eq!(format!("{open:?}"), r#"OpenAccount { owner: "sam", tax_id: <redacted> }"#);
/// assert_ne!(open.tax_id, Redacted::new("tax-kim".into()));
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// `value`, wrapped so that no report prints it.
    #[must_use]
    pub fn new(value: T) -> Redacted<T> {
        Redacted(value)
    }

    /// The value, for the code that may see it.
    #[must_use]
    pub fn value(&self) -> &T {
        &self.0
    }

    /// Unwrap and return the inner value.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> AsRef<T> for Redacted<T> {
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T: Message> Message for Redacted<T> {
    fn tag(&self) -> &str {
        self.0.tag()
    }
    fn seal(&mut self, seal: &mut Seal) {
        self.0.seal(seal);
    }
    fn unsealed(&self) -> Option<&str> {
        self.0.unsealed()
    }
}

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Redacted<T> {
        Redacted(value)
    }
}

impl<T> Debug for Redacted<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

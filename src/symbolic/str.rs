//! `Str`: a string that is concrete in stories and symbolic in proofs. A
//! proof follows equality and `clone` only.

use super::backend::{self, Handle, Known};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::panic::Location;
use std::sync::Arc;

/// A string id or name. A proof follows equality and `clone`; anything else
/// done to a symbolic one (`as_str`, formatting, hashing) is reported as not
/// supported.
#[derive(Clone)]
pub struct Str(Repr);

#[derive(Clone)]
enum Repr {
    Concrete(Arc<str>),
    Symbolic(Handle),
}

impl Str {
    /// A concrete `Str`: the text a story writes.
    #[must_use]
    pub fn new(value: &str) -> Str {
        Str(Repr::Concrete(value.into()))
    }

    /// The text. In a proof, reading a symbolic one out is not followed.
    ///
    /// # Panics
    /// On a symbolic value.
    #[must_use]
    #[track_caller]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Concrete(value) => value,
            Repr::Symbolic(_) => {
                backend::unsupported("a symbolic Str read as text", Some(Location::caller()))
            }
        }
    }

    /// The value a [`Backend`](super::backend::Backend) made: known, or the term it stands for.
    pub(super) fn from_known(known: Known<String>) -> Str {
        match known {
            Known::Concrete(value) => Str::from(value),
            Known::Symbolic(handle) => Str(Repr::Symbolic(handle)),
        }
    }

    /// The text, or the term it stands for: what a
    /// [`Backend`](super::backend::Backend) reads an operand with.
    #[must_use]
    fn known(&self) -> Known<&str> {
        match &self.0 {
            Repr::Concrete(value) => Known::Concrete(value),
            Repr::Symbolic(handle) => Known::Symbolic(*handle),
        }
    }

    fn equals(&self, other: &Str, at: &'static Location<'static>) -> bool {
        if let (Repr::Concrete(a), Repr::Concrete(b)) = (&self.0, &other.0) {
            return a == b;
        }
        backend::needed().str_eq(self.known(), other.known(), at)
    }
}

impl Default for Str {
    fn default() -> Self {
        Str::new("")
    }
}
impl From<&str> for Str {
    fn from(value: &str) -> Self {
        Str::new(value)
    }
}
impl From<String> for Str {
    fn from(value: String) -> Self {
        Str(Repr::Concrete(value.into()))
    }
}
impl From<&Str> for String {
    #[track_caller]
    fn from(value: &Str) -> Self {
        value.as_str().to_string()
    }
}
impl From<Str> for String {
    #[track_caller]
    fn from(value: Str) -> Self {
        value.as_str().to_string()
    }
}

impl PartialEq for Str {
    #[track_caller]
    fn eq(&self, other: &Str) -> bool {
        self.equals(other, Location::caller())
    }
}
impl Eq for Str {}
impl PartialEq<&str> for Str {
    #[track_caller]
    fn eq(&self, other: &&str) -> bool {
        self.equals(&Str::new(other), Location::caller())
    }
}
impl PartialEq<str> for Str {
    #[track_caller]
    fn eq(&self, other: &str) -> bool {
        self.equals(&Str::new(other), Location::caller())
    }
}

// Formatting reaches a value through `core::fmt`, which passes on no caller:
// what is not followed has no line of the domain's code to name.
impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Concrete(value) => fmt::Debug::fmt(&**value, f),
            Repr::Symbolic(_) => backend::unsupported(FORMATTED, None),
        }
    }
}
impl fmt::Display for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Concrete(value) => fmt::Display::fmt(&**value, f),
            Repr::Symbolic(_) => backend::unsupported(FORMATTED, None),
        }
    }
}

const FORMATTED: &str = "a symbolic Str formatted ({:?} or {})";

/// While a proof runs every `Str` hashes alike, as every [`Int`](super::Int)
/// does: whether two values are equal is decided per path. Outside a proof
/// a `Str` hashes by its text.
impl Hash for Str {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if backend::proving() {
            return;
        }
        match &self.0 {
            Repr::Concrete(value) => value.hash(state),
            Repr::Symbolic(_) => backend::unsupported("a symbolic Str hashed", None),
        }
    }
}

impl crate::message::Message for Str {
    fn tag(&self) -> &'static str {
        "Str"
    }
    fn seal(&mut self, _: &mut crate::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

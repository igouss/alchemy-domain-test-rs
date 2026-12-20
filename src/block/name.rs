use std::borrow::{Borrow, Cow};
use std::cmp::Ordering;
use std::convert::Infallible;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::str::FromStr;
use std::sync::Arc;

/// Implements [`Block`](trait@Block): the block is named after its type,
/// unless `#[block(name = "..")]` gives it another name (a stored name, kept
/// apart from the Rust name). It is for a block whose trait is implemented
/// by hand: an aggregate, a rewrite, a compaction. The derive of a block
/// that only declares (`#[derive(View)]`, `#[derive(Policy)]`, ..) names it
/// itself.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::rewrite::Compaction;
/// # use bank_domain::{Account, AccountEvent, AccountState};
/// /// Replaces an account's history with nothing.
/// #[derive(Debug, Block)]
/// #[block(name = "Forget")]
/// struct ForgetEverything;
///
/// impl Compaction for ForgetEverything {
///     type Aggregate = Account;
///     fn rollup(_: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
///         Vec::new()
///     }
/// }
///
/// assert_eq!(ForgetEverything::NAME, "Forget");
/// ```
///
/// A name is a string, never empty:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Debug, Block)]
/// #[block(name = "")]
/// struct Nameless;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Block;

/// A block of a model (an aggregate, a command, a view, a policy, ..): what
/// reports, stores (`Account/a-1`) and the model's problems name it by.
///
/// Every block's derive implements it, naming the block after its type, and
/// [`#[derive(Block)]`](macro@Block) does for a block whose trait is
/// implemented by hand, as [its example](derive@crate::Block#examples) shows.
/// A decision is not a block of its own name: it is named after the command
/// it decides, as upstream's is.
pub trait Block {
    /// The block's name: its type's, unless its derive says `name = ".."`.
    const NAME: &'static str;
}

/// A name, cheap to clone: a typed block's name is its `&'static str` (no
/// allocation), a name made at run time is shared. Two names are equal when
/// their text is, however each is held. A name crosses threads, as a report
/// that names a rule does. See [the module's example](crate::block#examples).
#[derive(Clone)]
pub struct Name(Repr);

#[derive(Clone)]
enum Repr {
    Static(&'static str),
    Shared(Arc<str>),
}

impl Name {
    #[must_use]
    pub(crate) const fn of_static(name: &'static str) -> Name {
        Name(Repr::Static(name))
    }

    /// A name created from borrowed text.
    #[must_use]
    pub fn new(name: &str) -> Name {
        Name(Repr::Shared(name.into()))
    }

    /// Its text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Static(name) => name,
            Repr::Shared(name) => name,
        }
    }

    #[must_use]
    pub(crate) fn to_cow(&self) -> Cow<'static, str> {
        match &self.0 {
            Repr::Static(name) => Cow::Borrowed(name),
            Repr::Shared(name) => Cow::Owned(name.to_string()),
        }
    }
}

impl Default for Name {
    fn default() -> Name {
        Name::of_static("")
    }
}

impl Deref for Name {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for Name {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Name) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Name {}

impl PartialEq<str> for Name {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Name {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for Name {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other.as_str()
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Name) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Name) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl Hash for Name {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl From<&'static str> for Name {
    fn from(name: &'static str) -> Name {
        Name::of_static(name)
    }
}

impl From<String> for Name {
    fn from(name: String) -> Name {
        Name(Repr::Shared(name.into()))
    }
}

impl From<Arc<str>> for Name {
    fn from(name: Arc<str>) -> Name {
        Name(Repr::Shared(name))
    }
}

impl From<Cow<'static, str>> for Name {
    fn from(name: Cow<'static, str>) -> Name {
        match name {
            Cow::Borrowed(text) => Name::of_static(text),
            Cow::Owned(text) => Name::from(text),
        }
    }
}

impl FromStr for Name {
    type Err = Infallible;

    fn from_str(name: &str) -> Result<Name, Infallible> {
        Ok(Name::new(name))
    }
}

impl From<Name> for String {
    fn from(name: Name) -> String {
        name.as_str().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::Name;
    use std::collections::HashMap;

    #[test]
    fn names_are_their_text_however_held() {
        let typed = Name::of_static("Account");
        let made = Name::new("Account");
        assert_eq!(typed, made);
        assert_eq!(typed, "Account");
        let mut by_name = HashMap::new();
        by_name.insert(made, 1);
        assert_eq!(by_name.get("Account"), Some(&1));
        assert_eq!(format!("{typed} {typed:?}"), "Account \"Account\"");
    }
}

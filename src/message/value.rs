//! What a message is: a value a model's blocks exchange, which a story
//! compares, prints and names by its tag.

use crate::vault::Seal;
use std::convert::Infallible;
use std::fmt::Debug;

/// `#[derive(Message)]`: a struct is tagged with its name, an enum with its
/// variant's, which it lists as its [`VARIANTS`](Message::VARIANTS). Feature
/// `derive` (on by default).
///
/// `#[message(tag = "..")]` on a struct or a variant gives it another tag,
/// as serde's `rename` does: an event keeps the name its upstream model
/// gives it, under a variant named as Rust names one.
///
/// ```
/// use alchemy_domain_test::prelude::*;
///
/// #[derive(Clone, Debug, PartialEq, Message)]
/// enum TrialEvent {
///     #[message(tag = "TrialStarted")]
///     Started,
///     Converted,
/// }
///
/// assert_eq!(TrialEvent::Started.tag(), "TrialStarted");
/// assert_eq!(TrialEvent::VARIANTS, [("Started", "TrialStarted"), ("Converted", "Converted")]);
/// ```
///
/// The attribute says nothing else:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message)]
/// enum TrialEvent {
///     #[message(name = "TrialStarted")]
///     Started,
/// }
/// ```
///
/// and no two variants share a tag:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message)]
/// enum TrialEvent {
///     #[message(tag = "Converted")]
///     Started,
///     Converted,
/// }
/// ```
///
/// and a tag is not empty:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message)]
/// #[message(tag = "")]
/// struct Started;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Message;

/// Anything a model records, sends or answers with: an event, a command, a
/// rejection, a reply, a state.
///
/// A story compares messages with `==`, prints them with `{:?}`, and names
/// them by their [`tag`](Self::tag). Derive it with the other three:
/// `#[derive(Clone, Debug, PartialEq, Message)]` (feature `derive`, on by
/// default) tags a struct with its name and an enum with its variant's (or
/// with the tag `#[message(tag = "..")]` gives), and
/// visits every field for the [sealed values](crate::vault::Sealed) it holds: each
/// field's type is a `Message` too.
pub trait Message: Clone + Debug + PartialEq + 'static {
    /// What a report names the message by: an event in "events so far", a
    /// rejection no step asserts. An enum's variant (`MoneyDeposited`), a
    /// struct's name (`DepositMoney`), or the tag `#[message(tag = "..")]`
    /// gives.
    fn tag(&self) -> &str;

    /// Seal every value it holds that waits to be sealed (made with
    /// [`Sealed::plain`](crate::vault::Sealed::plain)) under its subject's key, as
    /// upstream's `settle` does: the runtime seals every command so as it
    /// arrives and as it is scheduled, before anything decides or stores it.
    /// Only the runtime has a [`Seal`]. A message hands it to each of its
    /// fields; a value that holds nothing sealed does nothing.
    fn seal(&mut self, seal: &mut Seal);

    /// The subject of the first value it holds that is still plain, if any
    /// (upstream's `findPlain`): the runtime stores no event that holds one.
    /// A message asks each of its fields, in order.
    fn unsealed(&self) -> Option<&str>;

    /// An enum's variants, each one's name (without its `r#`) and its tag, in
    /// declaration order: what [`variants!`](crate::variants) checks the
    /// variants it names against. `#[derive(Message)]` lists them; any
    /// other message lists none.
    const VARIANTS: &'static [(&'static str, &'static str)] = &[];
}

/// Messages of the standard library's types, tagged by the type (`String`,
/// `i64`, `()`, `Vec`), or by the variant for an enum (`Some`, `Ok`).
/// These hold nothing sealed.
macro_rules! tagged_by_type {
    ($($ty:ty => $tag:literal),* $(,)?) => {
        $(impl Message for $ty {
            fn tag(&self) -> &'static str {
                $tag
            }
            fn seal(&mut self, _: &mut Seal) {}
            fn unsealed(&self) -> Option<&str> {
                None
            }
        })*
    };
}

tagged_by_type! {
    () => "()", bool => "bool", char => "char", String => "String", &'static str => "str",
    i8 => "i8", i16 => "i16", i32 => "i32", i64 => "i64", i128 => "i128", isize => "isize",
    u8 => "u8", u16 => "u16", u32 => "u32", u64 => "u64", u128 => "u128", usize => "usize",
    f32 => "f32", f64 => "f64", std::time::Duration => "Duration",
}

impl Message for Infallible {
    fn tag(&self) -> &str {
        match *self {}
    }
    fn seal(&mut self, _: &mut Seal) {
        match *self {}
    }
    fn unsealed(&self) -> Option<&str> {
        match *self {}
    }
}

impl<T: Message> Message for Option<T> {
    fn tag(&self) -> &'static str {
        match self {
            Some(_) => "Some",
            None => "None",
        }
    }
    fn seal(&mut self, seal: &mut Seal) {
        if let Some(value) = self {
            value.seal(seal);
        }
    }
    fn unsealed(&self) -> Option<&str> {
        self.as_ref().and_then(Message::unsealed)
    }
}

impl<T: Message, E: Message> Message for Result<T, E> {
    fn tag(&self) -> &'static str {
        match self {
            Ok(_) => "Ok",
            Err(_) => "Err",
        }
    }
    fn seal(&mut self, seal: &mut Seal) {
        match self {
            Ok(value) => value.seal(seal),
            Err(error) => error.seal(seal),
        }
    }
    fn unsealed(&self) -> Option<&str> {
        match self {
            Ok(value) => value.unsealed(),
            Err(error) => error.unsealed(),
        }
    }
}

impl<T: Message> Message for Vec<T> {
    fn tag(&self) -> &'static str {
        "Vec"
    }
    fn seal(&mut self, seal: &mut Seal) {
        for value in self {
            value.seal(seal);
        }
    }
    fn unsealed(&self) -> Option<&str> {
        self.iter().find_map(Message::unsealed)
    }
}

/// Its keys and values both. A key cannot change in place: one still plain
/// is sealed as the map is rebuilt.
impl<K: Message + Ord, V: Message> Message for std::collections::BTreeMap<K, V> {
    fn tag(&self) -> &'static str {
        "BTreeMap"
    }
    fn seal(&mut self, seal: &mut Seal) {
        if self.keys().all(|key| key.unsealed().is_none()) {
            for value in self.values_mut() {
                value.seal(seal);
            }
            return;
        }
        *self = std::mem::take(self)
            .into_iter()
            .map(|(mut key, mut value)| {
                key.seal(seal);
                value.seal(seal);
                (key, value)
            })
            .collect();
    }
    fn unsealed(&self) -> Option<&str> {
        self.iter().find_map(|(key, value)| key.unsealed().or_else(|| value.unsealed()))
    }
}

/// A box is what it holds.
impl<T: Message> Message for Box<T> {
    fn tag(&self) -> &str {
        (**self).tag()
    }
    fn seal(&mut self, seal: &mut Seal) {
        (**self).seal(seal);
    }
    fn unsealed(&self) -> Option<&str> {
        (**self).unsealed()
    }
}

macro_rules! tuples {
    ($($name:ident $at:tt)+) => {
        impl<$($name: Message),+> Message for ($($name,)+) {
            fn tag(&self) -> &'static str {
                "tuple"
            }
            fn seal(&mut self, seal: &mut Seal) {
                $(self.$at.seal(seal);)+
            }
            fn unsealed(&self) -> Option<&str> {
                None$(.or_else(|| self.$at.unsealed()))+
            }
        }
    };
}

tuples!(A 0);
tuples!(A 0 B 1);
tuples!(A 0 B 1 C 2);
tuples!(A 0 B 1 C 2 D 3);
tuples!(A 0 B 1 C 2 D 3 E 4);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5);

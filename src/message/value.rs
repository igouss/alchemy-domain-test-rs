use crate::vault::Seal;
use std::convert::Infallible;
use std::fmt::{self, Debug};

/// `#[derive(Message)]`: a struct is tagged with its name, an enum with its
/// variant's, which it lists as its [`VARIANTS`](Message::VARIANTS). Feature
/// `derive` (on by default).
///
/// `#[message(tag = "..")]` on a struct or a variant gives it another tag,
/// as serde's `rename` does: an event keeps the name its upstream model
/// gives it, under a variant named as Rust names one.
///
/// # Examples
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
/// `#[message(transparent)]` on a struct with one field writes it as that
/// field, so a newtype a message holds prints as the value it wraps, which a
/// `#[story]` reads back through [`Literal`](crate::story::Literal). Its tag
/// is still its name, and a command, which a story sends as itself, is never
/// transparent:
///
/// ```
/// use alchemy_domain_test::prelude::*;
///
/// #[derive(Clone, Debug, PartialEq, Message)]
/// #[message(transparent)]
/// struct Cents(u32);
///
/// assert_eq!(std::fmt::from_fn(|f| Cents(500).fmt_code(f)).to_string(), "500");
/// assert_eq!(Cents(500).tag(), "Cents");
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
///
/// and an enum's variant is never transparent:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Clone, Debug, PartialEq, Message)]
/// enum Amount {
///     #[message(transparent)]
///     Cents(u32),
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Message;

/// Anything a model records, sends or answers with: an event, a command, a
/// rejection, a reply, a state.
///
/// A story compares messages with `==`, prints them as code
/// ([`fmt_code`](Self::fmt_code)), and names them by their [`tag`](Self::tag).
/// Derive it with the other three,
/// `#[derive(Clone, Debug, PartialEq, Message)]`, as in [the derive's
/// example](derive@crate::Message#examples): it visits every field for the
/// [sealed values](crate::vault::Sealed) it holds, so each field's type is a
/// `Message` too.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a `Message`",
    label = "a message is data, which a story compares and prints as code",
    note = "derive it: `#[derive(Clone, Debug, PartialEq, Message)]`; what is not data (a handle, a pool, a token) is no message, and an application's state that holds it is a `Carrier` of its request contexts"
)]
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

    /// How a printed story writes it: as code that builds it, which a
    /// `#[story]` reads back. `#[derive(Message)]` writes it as a derived
    /// `Debug` does, with an enum's value named by its path
    /// (`AccountEvent::Withdrew { amount: 30 }`) and each field as its own
    /// type writes it, so a pasted story needs no variant imported, and a
    /// struct marked `#[message(transparent)]` as its one field. Any other
    /// message is written as its `Debug`; `Option`, `Result`, `Vec`,
    /// `VecDeque`, `BTreeSet`, `BTreeMap`, `Box` and tuples write what they hold this way.
    ///
    /// # Errors
    /// The formatter's.
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Debug::fmt(self, f)
    }
}

pub(crate) fn code<T: Message>(value: &T) -> impl Debug + fmt::Display + '_ {
    fmt::from_fn(move |f| value.fmt_code(f))
}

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
}

impl Message for f32 {
    fn tag(&self) -> &'static str {
        "f32"
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_nan() {
            f.write_str("f32::NAN")
        } else if *self == f32::INFINITY {
            f.write_str("f32::INFINITY")
        } else if *self == f32::NEG_INFINITY {
            f.write_str("f32::NEG_INFINITY")
        } else {
            Debug::fmt(self, f)
        }
    }
}

impl Message for f64 {
    fn tag(&self) -> &'static str {
        "f64"
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_nan() {
            f.write_str("f64::NAN")
        } else if *self == f64::INFINITY {
            f.write_str("f64::INFINITY")
        } else if *self == f64::NEG_INFINITY {
            f.write_str("f64::NEG_INFINITY")
        } else {
            Debug::fmt(self, f)
        }
    }
}

impl Message for std::time::Duration {
    fn tag(&self) -> &'static str {
        "Duration"
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.subsec_nanos() == 0 {
            write!(f, "Duration::from_secs({})", self.as_secs())
        } else if self.subsec_nanos().is_multiple_of(1_000_000)
            && u64::try_from(self.as_millis()).is_ok()
        {
            write!(f, "Duration::from_millis({})", self.as_millis())
        } else {
            write!(f, "Duration::new({}, {})", self.as_secs(), self.subsec_nanos())
        }
    }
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
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Some(value) => f.debug_tuple("Some").field(&code(value)).finish(),
            None => f.write_str("None"),
        }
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
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ok(value) => f.debug_tuple("Ok").field(&code(value)).finish(),
            Err(error) => f.debug_tuple("Err").field(&code(error)).finish(),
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
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter().map(code)).finish()
    }
}

impl<T: Message> Message for std::collections::VecDeque<T> {
    fn tag(&self) -> &'static str {
        "VecDeque"
    }
    fn seal(&mut self, seal: &mut Seal) {
        for value in self {
            value.seal(seal);
        }
    }
    fn unsealed(&self) -> Option<&str> {
        self.iter().find_map(Message::unsealed)
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter().map(code)).finish()
    }
}

impl<T: Message + Ord> Message for std::collections::BTreeSet<T> {
    fn tag(&self) -> &'static str {
        "BTreeSet"
    }
    fn seal(&mut self, seal: &mut Seal) {
        if self.is_empty() {
            return;
        }
        *self = std::mem::take(self)
            .into_iter()
            .map(|mut value| {
                value.seal(seal);
                value
            })
            .collect();
    }
    fn unsealed(&self) -> Option<&str> {
        self.iter().find_map(Message::unsealed)
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter().map(code)).finish()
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
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return f.write_str("BTreeMap::new()");
        }
        f.write_str("BTreeMap::from(")?;
        f.debug_list()
            .entries(self.iter().map(|(key, value)| (code(key), code(value))))
            .finish()?;
        f.write_str(")")
    }
}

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
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt_code(f)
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
            fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple("")$(.field(&code(&self.$at)))+.finish()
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
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10 L 11);

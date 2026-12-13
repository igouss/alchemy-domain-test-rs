//! Messages: the values a model's blocks exchange (commands, events, states,
//! rejections, replies, inputs and outputs), as a story compares and prints
//! them, with `PartialEq` and `Debug`; and how a handler ends: an [`Exit`],
//! whose `Die` holds a [`Defect`].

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

mod variants;

pub use variants::Variants;

use crate::dynamic::{Fault, Val};
use crate::vault::Seal;
use std::fmt::{self, Debug};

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

impl Message for Never {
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

/// A value a report never prints: its `Debug` form is `<redacted>`, in every
/// message, step list and failure, while a story still compares it by value
/// (an event with the wrong redacted field fails its `then`). Wrap personal
/// or secret fields of events, commands and states in it. A redacted message
/// keeps its tag: a variant's name is not what it holds.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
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

    /// The value, unwrapped, for the code that may see it.
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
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

/// A value a typed block is handed, taken back as its type: the model's
/// checks make each value a block is handed one of its types, so another
/// is a fault of the host.
pub(crate) fn typed<'v, T: 'static>(value: &'v Val, what: &str) -> Result<&'v T, Fault> {
    value.downcast_ref::<T>().ok_or_else(|| {
        Fault::new(format!("{what} is a {}, not a {}", value.tag(), short_type_name::<T>()))
    })
}

/// The rejection of a command that is never refused, and the error of an
/// operation that never fails.
pub use std::convert::Infallible as Never;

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

/// What a task, a call or a handler died with: a defect, said in words
/// (upstream's `String(defect)`), and the value it died with, when it died
/// with one (upstream's defect itself). It kills the policy's reaction or the
/// saga run it reaches; a saga run's status keeps it.
#[derive(Clone)]
pub struct Defect {
    message: String,
    value: Option<Val>,
}

impl Defect {
    /// A defect, said in words.
    pub fn new(message: impl Into<String>) -> Defect {
        Defect { message: message.into(), value: None }
    }

    /// A defect that is `value`, said in words as `message` (upstream's
    /// `String(defect)`).
    pub fn with_value<T: Message>(message: impl Into<String>, value: T) -> Defect {
        Defect::with_val(message, Val::new(value))
    }

    /// A defect that is `value`, as a model defined at run time holds it.
    pub(crate) fn with_val(message: impl Into<String>, value: Val) -> Defect {
        Defect { message: message.into(), value: Some(value) }
    }

    /// What it says.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The value it died with, if it died with one of type `T`.
    #[must_use]
    pub fn value<T: 'static>(&self) -> Option<&T> {
        self.value.as_ref()?.downcast_ref()
    }
}

/// Two defects are equal when they say the same, as upstream compares
/// `String(defect)`.
impl PartialEq for Defect {
    fn eq(&self, other: &Defect) -> bool {
        self.message == other.message
    }
}

impl Eq for Defect {}

impl From<String> for Defect {
    fn from(message: String) -> Defect {
        Defect::new(message)
    }
}

impl From<&str> for Defect {
    fn from(message: &str) -> Defect {
        Defect::new(message)
    }
}

impl fmt::Display for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Defect {}

/// As its words are written in Rust: `"socket closed"`.
impl fmt::Debug for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.message, f)
    }
}

/// How a call to an external operation ended: its output, its declared
/// error, or a defect (the transport broke, say), which kills the policy or
/// saga run that made the call. An adapter that never dies returns a
/// `Result`, which converts.
#[derive(Clone, Debug, PartialEq)]
pub enum Exit<T, E> {
    /// It succeeded with this: an operation's output, a query's answer, a command's reply.
    Success(T),
    /// It ended with the error it declares: an operation's error, a rejection.
    Failure(E),
    /// It died of a defect: a call's death kills the policy or saga run that made it.
    Die(Defect),
}

impl<T, E> Exit<T, E> {
    /// The same ending, with its output mapped (as `Result::map`).
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Exit<U, E> {
        match self {
            Exit::Success(value) => Exit::Success(f(value)),
            Exit::Failure(error) => Exit::Failure(error),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }

    /// The same ending, with its error mapped (as `Result::map_err`).
    pub fn map_err<F>(self, f: impl FnOnce(E) -> F) -> Exit<T, F> {
        match self {
            Exit::Success(value) => Exit::Success(value),
            Exit::Failure(error) => Exit::Failure(f(error)),
            Exit::Die(defect) => Exit::Die(defect),
        }
    }
}

impl<T: Message, E: Message> Exit<T, E> {
    /// The same ending, its output and error as the runtime holds them.
    pub(crate) fn erased(self) -> Exit<Val, Val> {
        self.map(Val::new).map_err(Val::new)
    }
}

impl<T, E> From<Result<T, E>> for Exit<T, E> {
    fn from(result: Result<T, E>) -> Self {
        match result {
            Ok(value) => Exit::Success(value),
            Err(error) => Exit::Failure(error),
        }
    }
}

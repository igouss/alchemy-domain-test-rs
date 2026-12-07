//! Messages: the values a model's blocks exchange (commands, events, states,
//! rejections, replies, inputs and outputs), as a story compares and prints
//! them, with `PartialEq` and `Debug`; and how a handler ends: an [`Exit`],
//! whose `Die` holds a [`Defect`].

/// `#[derive(Message)]`: a struct is tagged with its name, an enum with its
/// variant's. Feature `derive` (on by default).
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Message;

use crate::dynamic::{Fault, Val};
use crate::vault::Seal;
use std::fmt::{self, Debug};
use std::marker::PhantomData;

/// Anything a model records, sends or answers with: an event, a command, a
/// rejection, a reply, a state.
///
/// A story compares messages with `==`, prints them with `{:?}`, and names
/// them by their [`tag`](Self::tag). Derive it with the other three:
/// `#[derive(Clone, Debug, PartialEq, Message)]` (feature `derive`, on by
/// default) tags a struct with its name and an enum with its variant's, and
/// visits every field for the [sealed values](crate::vault::Sealed) it holds: each
/// field's type is a `Message` too.
pub trait Message: Clone + Debug + PartialEq + 'static {
    /// What a report names the message by: an event in "events so far", a
    /// rejection no step asserts. An enum's variant (`MoneyDeposited`), a
    /// struct's name (`DepositMoney`).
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
}

/// Some of an event type's variants, by the tag each gives its events: the
/// events a projection consumes from a source ([`Projects::ON`](crate::projection::Projects::ON)),
/// or the ones a rewrite changes ([`Rewrite::CHANGES`](crate::rewrite::Rewrite::CHANGES)).
/// Upstream's `on` and a rewrite's `events`, which name its event classes.
/// Name them with [`variants!`](crate::variants), which checks that each is a
/// variant of the type: `variants![AccountEvent::Opened, AccountEvent::Noted]`.
/// It holds each variant's name, which is the tag the derived
/// [`Message`](derive@crate::message::Message) gives its events.
pub struct Variants<E> {
    /// `None`: every variant.
    tags: Option<&'static [&'static str]>,
    event: PhantomData<fn(&E)>,
}

impl<E> Variants<E> {
    /// Every variant.
    pub const ALL: Variants<E> = Variants {
        tags: None,
        event: PhantomData,
    };

    /// The variants whose events are tagged `tags`, as [`variants!`](crate::variants)
    /// names them.
    #[must_use]
    pub const fn of(tags: &'static [&'static str]) -> Variants<E> {
        Variants {
            tags: Some(tags),
            event: PhantomData,
        }
    }

    /// The tags of the variants it holds; `None` when it holds every one.
    #[must_use]
    pub const fn tags(&self) -> Option<&'static [&'static str]> {
        self.tags
    }
}

impl<E> Clone for Variants<E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E> Copy for Variants<E> {}

impl<E> Debug for Variants<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.tags {
            None => f.write_str("Variants::ALL"),
            Some(tags) => f.debug_tuple("Variants").field(&tags).finish(),
        }
    }
}

/// Some variants of an event enum, each named by its path, as a
/// [`Variants`] of the enum: `variants![AccountEvent::Opened, AccountEvent::Noted]`.
/// Each must be a variant of the first one's enum, or it does not compile.
#[macro_export]
macro_rules! variants {
    ($event:ident :: $variant:ident $(, $events:ident :: $variants:ident)* $(,)?) => {{
        let _: fn(&$event) -> bool =
            |event| ::core::matches!(event, $event::$variant { .. } $(| $events::$variants { .. })*);
        $crate::message::Variants::<$event>::of(&[
            ::core::stringify!($variant) $(, ::core::stringify!($variants))*
        ])
    }};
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
        self.iter()
            .find_map(|(key, value)| key.unsealed().or_else(|| value.unsealed()))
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
    #[must_use]
    pub fn new(value: T) -> Redacted<T> {
        Redacted(value)
    }

    /// The value, for the code that may see it.
    #[must_use]
    pub fn value(&self) -> &T {
        &self.0
    }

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
        Fault::new(format!(
            "{what} is a {}, not a {}",
            value.tag(),
            short_type_name::<T>()
        ))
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
        Defect {
            message: message.into(),
            value: None,
        }
    }

    /// A defect that is `value`, said in words as `message` (upstream's
    /// `String(defect)`).
    pub fn with_value<T: Message>(message: impl Into<String>, value: T) -> Defect {
        Defect::with_val(message, Val::new(value))
    }

    /// A defect that is `value`, as a model defined at run time holds it.
    pub fn with_val(message: impl Into<String>, value: Val) -> Defect {
        Defect {
            message: message.into(),
            value: Some(value),
        }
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

    /// The value it died with, if it died with one.
    #[must_use]
    pub fn val(&self) -> Option<&Val> {
        self.value.as_ref()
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
    Success(T),
    Failure(E),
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
    pub fn erased(self) -> Exit<Val, Val> {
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

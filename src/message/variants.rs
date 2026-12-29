use crate::Message;
use std::fmt::{self, Debug};
use std::marker::PhantomData;

/// Some of an event type's variants: the events a projection consumes from a
/// source ([`Projects::ON`](crate::projection::Projects::ON)), or the ones a
/// rewrite changes ([`Rewrite::CHANGES`](crate::rewrite::Rewrite::CHANGES)).
/// Upstream's `on` and a rewrite's `events`, which name its event classes.
/// Name them with [`variants!`](crate::variants), as [the module's
/// example](crate::message#examples) does.
pub struct Variants<E> {
    /// `None`: every variant.
    named: Option<Named>,
    event: PhantomData<fn(&E)>,
}

#[derive(Clone, Copy)]
struct Named {
    paths: &'static [&'static str],
    variants: &'static [(&'static str, &'static str)],
}

impl<E> Variants<E> {
    /// Every variant.
    pub const ALL: Variants<E> = Variants { named: None, event: PhantomData };

    /// The tags of the variants it holds, in declaration order; `None` when
    /// it holds every one.
    #[must_use]
    pub fn tags(&self) -> Option<impl Iterator<Item = &'static str>> {
        self.named.map(|Named { paths, variants }| {
            variants
                .iter()
                .filter(move |(name, _)| paths.iter().any(|path| variant_name(path) == *name))
                .map(|(_, tag)| *tag)
        })
    }
}

impl<E: Message> Variants<E> {
    /// The variants at `paths` (`"AccountEvent::Opened"`), as
    /// [`variants!`](crate::variants) names them, with `_is_one`, true of
    /// an event of one of them, to tie the paths to `E`; `None` unless
    /// every variant's name is one of `E`'s [`VARIANTS`](Message::VARIANTS).
    #[must_use]
    pub const fn of(
        paths: &'static [&'static str],
        _is_one: fn(&E) -> bool,
    ) -> Option<Variants<E>> {
        if !all_known::<E>(paths) {
            return None;
        }
        Some(Variants { named: Some(Named { paths, variants: E::VARIANTS }), event: PhantomData })
    }
}

const fn all_known<E: Message>(paths: &[&'static str]) -> bool {
    match paths {
        [] => true,
        [first, rest @ ..] => is_variant::<E>(variant_name(first)) && all_known::<E>(rest),
    }
}

/// The variant's name at the end of a path, without its `r#`:
/// `"crate :: events :: AccountEvent :: r#Opened"` names `Opened`.
const fn variant_name(path: &'static str) -> &'static str {
    let bytes = path.as_bytes();
    let mut start = last_segment_start(bytes);
    if bytes.len() - start > 2 && bytes[start] == b'r' && bytes[start + 1] == b'#' {
        start += 2;
    }
    path.split_at(start).1
}

const fn last_segment_start(bytes: &[u8]) -> usize {
    match bytes {
        [] => 0,
        [.., b':' | b' '] => bytes.len(),
        [init @ .., _] => last_segment_start(init),
    }
}

const fn is_variant<E: Message>(name: &str) -> bool {
    is_variant_in(E::VARIANTS, name.as_bytes())
}

const fn is_variant_in(variants: &[(&str, &str)], name: &[u8]) -> bool {
    match variants {
        [] => false,
        [(variant, _), rest @ ..] => same(variant.as_bytes(), name) || is_variant_in(rest, name),
    }
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    match (a, b) {
        ([], []) => true,
        ([ah, at @ ..], [bh, bt @ ..]) => *ah == *bh && same(at, bt),
        _ => false,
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
        match self.tags() {
            None => f.write_str("Variants::ALL"),
            Some(tags) => f.debug_tuple("Variants").field(&tags.collect::<Vec<_>>()).finish(),
        }
    }
}

/// Some variants of an event enum, each named by its path, as a
/// [`Variants`] of the enum.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::message::Variants;
/// use alchemy_domain_test::prelude::*;
///
/// #[derive(Clone, Debug, PartialEq, Message)]
/// enum AccountEvent { Opened, Noted { note: String }, Closed }
///
/// const NOTES: Variants<AccountEvent> = variants![AccountEvent::Opened, AccountEvent::Noted];
/// assert_eq!(NOTES.tags().map(Iterator::count), Some(2));
/// ```
///
/// Each must be a variant of one enum, which lists it in its
/// [`VARIANTS`](Message::VARIANTS) (`#[derive(Message)]` does), or it does
/// not compile. An enum whose `tag` is written by hand lists none, so its
/// tags cannot drift from the variants a projection or a rewrite names:
///
/// ```compile_fail,E0080
/// use alchemy_domain_test::prelude::*;
/// use alchemy_domain_test::message::Variants;
/// use alchemy_domain_test::vault::Seal;
///
/// #[derive(Clone, Debug, PartialEq)]
/// enum AccountEvent {
///     Opened,
/// }
///
/// impl Message for AccountEvent {
///     fn tag(&self) -> &str {
///         "opened"
///     }
///     fn seal(&mut self, _: &mut Seal) {}
///     fn unsealed(&self) -> Option<&str> {
///         None
///     }
/// }
///
/// const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];
/// ```
///
/// Nor does a variant whose name its enum's `VARIANTS` does not list:
///
/// ```compile_fail,E0080
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::message::Variants;
/// # use alchemy_domain_test::vault::Seal;
/// # #[derive(Clone, Debug, PartialEq)]
/// # enum AccountEvent {
/// #     Opened,
/// # }
/// impl Message for AccountEvent {
///     const VARIANTS: &'static [(&'static str, &'static str)] = &[("opened", "opened")];
///
///     fn tag(&self) -> &str {
///         "opened"
///     }
///     fn seal(&mut self, _: &mut Seal) {}
///     fn unsealed(&self) -> Option<&str> {
///         None
///     }
/// }
///
/// const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];
/// ```
#[macro_export]
macro_rules! variants {
    ($($($segment:ident)::+),+ $(,)?) => {
        const {
            match $crate::message::Variants::of(
                &[$(::core::stringify!($($segment)::+)),+],
                |event| ::core::matches!(event, $($($segment)::+ { .. })|+),
            ) {
                ::core::option::Option::Some(variants) => variants,
                ::core::option::Option::None => ::core::panic!(::core::concat!(
                    "variants![",
                    ::core::stringify!($($($segment)::+),+),
                    "]: a variant whose name is not one of its enum's Message::VARIANTS"
                )),
            }
        }
    };
}

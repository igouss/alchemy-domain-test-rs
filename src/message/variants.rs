//! Some of an event enum's variants, named by their paths and checked
//! against the tags its `#[derive(Message)]` lists.

use super::Message;
use std::fmt::{self, Debug};
use std::marker::PhantomData;

/// An enum whose events are tagged with their variant's name, and the
/// tag of each variant: what [`variants!`](crate::variants) checks the
/// variants it names against. `#[derive(Message)]` implements it on an
/// enum, and its `tag` reads its tags from `TAGS`.
pub trait VariantTags: Message {
    /// The tag of each variant, in declaration order.
    const TAGS: &'static [&'static str];
}

/// Some of an event type's variants: the events a projection consumes from a
/// source ([`Projects::ON`](crate::projection::Projects::ON)), or the ones a
/// rewrite changes ([`Rewrite::CHANGES`](crate::rewrite::Rewrite::CHANGES)).
/// Upstream's `on` and a rewrite's `events`, which name its event classes.
/// Name them with [`variants!`](crate::variants):
/// `variants![AccountEvent::Opened, AccountEvent::Noted]`.
pub struct Variants<E> {
    /// Each variant's path, as [`variants!`](crate::variants) names it;
    /// `None`: every variant.
    paths: Option<&'static [&'static str]>,
    event: PhantomData<fn(&E)>,
}

impl<E> Variants<E> {
    /// Every variant.
    pub const ALL: Variants<E> = Variants {
        paths: None,
        event: PhantomData,
    };

    /// The tags of the variants it holds; `None` when it holds every one.
    #[must_use]
    pub fn tags(&self) -> Option<impl Iterator<Item = &'static str>> {
        self.paths
            .map(|paths| paths.iter().map(|path| variant_name(path)))
    }
}

impl<E: VariantTags> Variants<E> {
    /// The variants at `paths` (`"AccountEvent::Opened"`), as
    /// [`variants!`](crate::variants) names them, with `_is_one`, true of
    /// an event of one of them, to tie the paths to `E`; `None` unless
    /// every variant's name is one of `E`'s [`TAGS`](VariantTags::TAGS).
    #[must_use]
    pub const fn of(
        paths: &'static [&'static str],
        _is_one: fn(&E) -> bool,
    ) -> Option<Variants<E>> {
        let mut at = 0;
        while at < paths.len() {
            if !is_tag::<E>(variant_name(paths[at])) {
                return None;
            }
            at += 1;
        }
        Some(Variants {
            paths: Some(paths),
            event: PhantomData,
        })
    }
}

/// The variant's name at the end of a path, without its `r#`:
/// `"crate :: events :: AccountEvent :: r#Opened"` names `Opened`.
const fn variant_name(path: &'static str) -> &'static str {
    let bytes = path.as_bytes();
    let mut start = bytes.len();
    while start > 0 && bytes[start - 1] != b':' && bytes[start - 1] != b' ' {
        start -= 1;
    }
    if bytes.len() - start > 2 && bytes[start] == b'r' && bytes[start + 1] == b'#' {
        start += 2;
    }
    path.split_at(start).1
}

const fn is_tag<E: VariantTags>(name: &str) -> bool {
    let mut at = 0;
    while at < E::TAGS.len() {
        if same(E::TAGS[at].as_bytes(), name.as_bytes()) {
            return true;
        }
        at += 1;
    }
    false
}

const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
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
            Some(tags) => f
                .debug_tuple("Variants")
                .field(&tags.collect::<Vec<_>>())
                .finish(),
        }
    }
}

/// Some variants of an event enum, each named by its path, as a
/// [`Variants`] of the enum: `variants![AccountEvent::Opened, AccountEvent::Noted]`.
/// Each must be a variant of one enum, which implements [`VariantTags`]
/// (`#[derive(Message)]` does), or it does not compile. An enum whose
/// `tag` is written by hand does not, so its tags cannot drift from the
/// variants a projection or a rewrite names:
///
/// ```compile_fail,E0277
/// use alchemy_domain_test::prelude::*;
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
/// Nor does a variant whose name its enum's `TAGS` does not list:
///
/// ```compile_fail,E0080
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::message::VariantTags;
/// # use alchemy_domain_test::vault::Seal;
/// # #[derive(Clone, Debug, PartialEq)]
/// # enum AccountEvent {
/// #     Opened,
/// # }
/// # impl Message for AccountEvent {
/// #     fn tag(&self) -> &str {
/// #         "opened"
/// #     }
/// #     fn seal(&mut self, _: &mut Seal) {}
/// #     fn unsealed(&self) -> Option<&str> {
/// #         None
/// #     }
/// # }
/// impl VariantTags for AccountEvent {
///     const TAGS: &'static [&'static str] = &["opened"];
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
                    "]: a variant whose name is not one of its enum's VariantTags::TAGS"
                )),
            }
        }
    };
}

//! Derives and the `#[story]` attribute for `alchemy-domain-test`:
//!
//! - `#[derive(Message)]`: a message's tag, which stories and reports name it
//!   by: its struct's name or its enum's variant's, or the tag
//!   `#[message(tag = "..")]` on it gives (and for an enum, `VariantTags`:
//!   each variant's name and tag, which `variants!` checks the variants it
//!   names against); and its visit of every field (each a `Message` too) for
//!   the sealed values it holds, which the runtime seals in a command and
//!   refuses to store plain in an event.
//! - `#[derive(Symbolic)]`: a fresh value of a struct is each field fresh, of
//!   an enum each variant explored with fresh fields; and `allowed`, whether
//!   a value is one `fresh` makes: each field in its range, at its default,
//!   and allowed by its own type.
//! - `#[story]`: a literal written where its place declares its type (a
//!   struct literal's field, a constructor's argument) is written as that
//!   type: documented as `alchemy_domain_test::story::story`.
//!
//! The three read their item with syn and write Rust with quote. What a
//! derive cannot derive is a compile error at the token that says why;
//! `#[story]` leaves an item it cannot read as written, for the compiler to
//! say why. A field takes
//! `#[symbolic(range = 0..=255)]` (an `Int` kept in a range: a narrow
//! integer) or `#[symbolic(default)]` (always `Default::default()`, for a
//! field a proof does not vary, and which a state a command leaves keeps
//! at its default, so its type is `PartialEq`).

mod item;
mod message;
mod story;
mod symbolic;

use proc_macro::TokenStream;

/// Implements `Symbolic`: see the crate's documentation.
#[proc_macro_derive(Symbolic, attributes(symbolic))]
pub fn derive_symbolic(input: TokenStream) -> TokenStream {
    symbolic::symbolic(input.into()).into()
}

/// Implements `Message`, and `VariantTags` on an enum: a struct's tag is its
/// name, an enum's its variant's, unless `#[message(tag = "..")]` on it gives
/// another; `seal` and `unsealed` visit every field, in order.
#[proc_macro_derive(Message, attributes(message))]
pub fn derive_message(input: TokenStream) -> TokenStream {
    message::message(input.into()).into()
}

/// Writes each literal of a story where its place declares its type as
/// that type: see `alchemy_domain_test::story::story`.
#[proc_macro_attribute]
pub fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    story::story(args.into(), item.into()).into()
}

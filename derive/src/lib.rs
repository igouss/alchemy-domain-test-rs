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
//! - `#[derive(Command)]`, `#[derive(Query)]`, `#[derive(View)]` and
//!   `#[derive(Stream)]`: a block's declaration, as `#[command(..)]`,
//!   `#[query(..)]`, `#[view(..)]` or `#[stream(..)]` says it: each type
//!   it leaves out is its default (no context `()`, no rejection `Never`,
//!   no reply `()`), and its name is the type's (a command's is its tag).
//! - `#[story]`: a literal written where its place declares its type (a
//!   struct literal's field, a constructor's argument) is written as that
//!   type: documented as `alchemy_domain_test::story::story`.
//!
//! They read their item with syn and write Rust with quote. What a
//! derive cannot derive is a compile error at the token that says why;
//! `#[story]` leaves an item it cannot read as written, for the compiler to
//! say why. A field takes
//! `#[symbolic(range = 0..=255)]` (an `Int` kept in a range: a narrow
//! integer) or `#[symbolic(default)]` (always `Default::default()`, for a
//! field a proof does not vary, and which a state a command leaves keeps
//! at its default, so its type is `PartialEq`).

mod declare;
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

/// Implements `Command`: see `alchemy_domain_test::aggregate::Command`.
#[proc_macro_derive(Command, attributes(command, message))]
pub fn derive_command(input: TokenStream) -> TokenStream {
    declare::command(input.into()).into()
}

/// Implements `Query`: see `alchemy_domain_test::query::Query`.
#[proc_macro_derive(Query, attributes(query))]
pub fn derive_query(input: TokenStream) -> TokenStream {
    declare::query(input.into()).into()
}

/// Implements `View`: see `alchemy_domain_test::view::View`.
#[proc_macro_derive(View, attributes(view))]
pub fn derive_view(input: TokenStream) -> TokenStream {
    declare::view(input.into()).into()
}

/// Implements `Stream`: see `alchemy_domain_test::projection::Stream`.
#[proc_macro_derive(Stream, attributes(stream))]
pub fn derive_stream(input: TokenStream) -> TokenStream {
    declare::stream(input.into()).into()
}

/// Writes each literal of a story where its place declares its type as
/// that type: see `alchemy_domain_test::story::story`.
#[proc_macro_attribute]
pub fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    story::story(args.into(), item.into()).into()
}

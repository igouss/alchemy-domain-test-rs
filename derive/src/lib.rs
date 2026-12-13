//! Derives and the `#[story]` attribute for `alchemy-domain-test`:
//!
//! - `#[derive(Message)]`: a message's tag, which stories and reports name it
//!   by: its struct's name or its enum's variant's, or the tag
//!   `#[message(tag = "..")]` on it gives (and for an enum, `VARIANTS`:
//!   each variant's name and tag, which `variants!` checks the variants it
//!   names against); and its visit of every field (each a `Message` too) for
//!   the sealed values it holds, which the runtime seals in a command and
//!   refuses to store plain in an event.
//! - `#[derive(Symbolic)]`: a fresh value of a struct is each field fresh, of
//!   an enum each variant explored with fresh fields; and `allowed`, whether
//!   a value is one `fresh` makes: each field in its range, at its default,
//!   and allowed by its own type.
//! - `#[derive(Block)]`: a block's name, the type's unless
//!   `#[block(name = "..")]` gives another, for a block whose trait is
//!   implemented by hand (an aggregate, a rewrite, a compaction).
//! - `#[derive(Command)]`, `#[derive(Query)]`, `#[derive(View)]`,
//!   `#[derive(Projection)]`, `#[derive(Stream)]`, `#[derive(Policy)]`,
//!   `#[derive(Saga)]` and `#[derive(Signal)]`: a block that only declares,
//!   as its attribute (`#[view(..)]`, ..) says: each type it leaves out is
//!   its default (no context `()`, no rejection `Infallible`, no reply `()`),
//!   and its name is the type's (a command's is its tag), as its `Block`.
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

/// Implements `Message`, an enum's with its `VARIANTS`: a struct's tag is its
/// name, an enum's its variant's, unless `#[message(tag = "..")]` on it gives
/// another; `seal` and `unsealed` visit every field, in order.
#[proc_macro_derive(Message, attributes(message))]
pub fn derive_message(input: TokenStream) -> TokenStream {
    message::message(input.into()).into()
}

/// Implements `Block`: see `alchemy_domain_test::block::Block`.
#[proc_macro_derive(Block, attributes(block))]
pub fn derive_block(input: TokenStream) -> TokenStream {
    declare::block(input.into()).into()
}

/// Implements `Block` and `Command`: see `alchemy_domain_test::aggregate::Command`.
#[proc_macro_derive(Command, attributes(command, message))]
pub fn derive_command(input: TokenStream) -> TokenStream {
    declare::command(input.into()).into()
}

/// Implements `Block` and `Query`: see `alchemy_domain_test::query::Query`.
#[proc_macro_derive(Query, attributes(query))]
pub fn derive_query(input: TokenStream) -> TokenStream {
    declare::query(input.into()).into()
}

/// Implements `Block` and `View`: see `alchemy_domain_test::view::View`.
#[proc_macro_derive(View, attributes(view))]
pub fn derive_view(input: TokenStream) -> TokenStream {
    declare::view(input.into()).into()
}

/// Implements `Block` and `Projection`: see `alchemy_domain_test::projection::Projection`.
#[proc_macro_derive(Projection, attributes(projection))]
pub fn derive_projection(input: TokenStream) -> TokenStream {
    declare::projection(input.into()).into()
}

/// Implements `Block` and `Stream`: see `alchemy_domain_test::stream::Stream`.
#[proc_macro_derive(Stream, attributes(stream))]
pub fn derive_stream(input: TokenStream) -> TokenStream {
    declare::stream(input.into()).into()
}

/// Implements `Block` and `Policy`: see `alchemy_domain_test::policy::Policy`.
#[proc_macro_derive(Policy, attributes(policy))]
pub fn derive_policy(input: TokenStream) -> TokenStream {
    declare::policy(input.into()).into()
}

/// Implements `Block` and `Saga`: see `alchemy_domain_test::saga::Saga`.
#[proc_macro_derive(Saga, attributes(saga))]
pub fn derive_saga(input: TokenStream) -> TokenStream {
    declare::saga(input.into()).into()
}

/// Implements `Block` and `Signal`: see `alchemy_domain_test::saga::Signal`.
#[proc_macro_derive(Signal, attributes(signal))]
pub fn derive_signal(input: TokenStream) -> TokenStream {
    declare::signal(input.into()).into()
}

/// Writes each literal of a story where its place declares its type as
/// that type: see `alchemy_domain_test::story::story`.
#[proc_macro_attribute]
pub fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    story::story(args.into(), item.into()).into()
}

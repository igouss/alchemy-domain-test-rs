//! Derives and the `#[story]` attribute for `alchemy-domain-test`:
//!
//! - `#[derive(Message)]`: a message's tag, which stories and reports name it
//!   by: its struct's name or its enum's variant's, or the tag
//!   `#[message(tag = "..")]` on it gives (and for an enum, `VARIANTS`:
//!   each variant's name and tag, which `variants!` checks the variants it
//!   names against); its visit of every field (each a `Message` too) for
//!   the sealed values it holds, which the runtime seals in a command and
//!   refuses to store plain in an event; and `fmt_code`, the code a printed
//!   story writes it as: a derived `Debug`'s, with an enum's value named by
//!   its path and each field written as code, or with
//!   `#[message(transparent)]` on a struct with one field, that field's.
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
//!   type: documented as `alchemy_domain_test::story`.
//!
//! What a derive cannot derive is a compile error at the token that says
//! why; `#[story]` leaves an item it cannot read as written, for the
//! compiler to say why.

mod declare;
mod item;
mod message;
mod story;

use proc_macro::TokenStream;

/// Implements `Message`: see the crate's documentation.
#[proc_macro_derive(Message, attributes(message))]
pub fn derive_message(input: TokenStream) -> TokenStream {
    message::message(input.into()).into()
}

/// Implements `Block`: see `alchemy_domain_test::Block`.
#[proc_macro_derive(Block, attributes(block))]
pub fn derive_block(input: TokenStream) -> TokenStream {
    declare::block(input.into()).into()
}

/// Implements `Block` and `Command`: see `alchemy_domain_test::Command`.
#[proc_macro_derive(Command, attributes(command, message))]
pub fn derive_command(input: TokenStream) -> TokenStream {
    declare::command(input.into()).into()
}

/// Implements `Block` and `Query`: see `alchemy_domain_test::query::Query`.
#[proc_macro_derive(Query, attributes(query))]
pub fn derive_query(input: TokenStream) -> TokenStream {
    declare::query(input.into()).into()
}

/// Implements `Block` and `View`: see `alchemy_domain_test::View`.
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

/// Implements `Block` and `Policy`: see `alchemy_domain_test::Policy`.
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
/// that type: see `alchemy_domain_test::story`.
#[proc_macro_attribute]
pub fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    story::story(args.into(), item.into()).into()
}

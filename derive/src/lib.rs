//! Derives and the `#[story]` attribute for `alchemy-domain-test`:
//!
//! - `#[derive(Message)]`: a message's tag, its struct's name or its enum's
//!   variant, which stories and reports name it by (and for an enum,
//!   `VariantTags`: each variant's tag, which `variants!` checks the
//!   variants it names against); and its visit of every
//!   field (each a `Message` too) for the sealed values it holds, which the
//!   runtime seals in a command and refuses to store plain in an event.
//! - `#[derive(Symbolic)]`: a fresh value of a struct is each field fresh, of
//!   an enum each variant explored with fresh fields; and `allowed`, whether
//!   a value is one `fresh` makes: each field in its range, at its default,
//!   and allowed by its own type.
//! - `#[story]`: a literal written where its place declares its type (a
//!   struct literal's field, a constructor's argument) is written as that
//!   type: documented as `alchemy_domain_test::story::story`.
//!
//! The derives read the tokens by hand. They read what a domain type is: a
//! struct (named, tuple or unit) or an enum, with generics and a `where`
//! clause. A field takes
//! `#[symbolic(range = 0..=255)]` (an `Int` kept in a range: a narrow
//! integer) or `#[symbolic(default)]` (always `Default::default()`, for a
//! field a proof does not vary, and which a state a command leaves keeps
//! at its default, so its type is `PartialEq`).

mod message;
mod read;
mod story;
mod symbolic;

use proc_macro::TokenStream;

use message::message;
use read::read_item;
use symbolic::symbolic;

/// Where each name the derives write lives in `alchemy-domain-test`, which a
/// domain crate depends on as `alchemy_domain_test`.
const MESSAGE: &str = "::alchemy_domain_test::message::Message";
const SYMBOLIC: &str = "::alchemy_domain_test::symbolic::Symbolic";
const ASSUME: &str = "::alchemy_domain_test::symbolic::assume";
const CHOOSE: &str = "::alchemy_domain_test::symbolic::choose";
const SEAL: &str = "::alchemy_domain_test::vault::Seal";
const VARIANT_TAGS: &str = "::alchemy_domain_test::message::VariantTags";

/// Implements `Symbolic`: see the crate's documentation.
///
/// # Panics
/// Never: what it writes is Rust, or a `compile_error!` saying what it could not read.
#[proc_macro_derive(Symbolic, attributes(symbolic))]
pub fn derive_symbolic(input: TokenStream) -> TokenStream {
    emit(read_item(input, "Symbolic").map(|item| symbolic(&item)))
}

/// Implements `Message`: a struct's tag is its name, an enum's the variant's,
/// read from the `VariantTags` it implements on an enum; `seal` and
/// `unsealed` visit every field, in order.
///
/// # Panics
/// Never: what it writes is Rust, or a `compile_error!` saying what it could not read.
#[proc_macro_derive(Message)]
pub fn derive_message(input: TokenStream) -> TokenStream {
    emit(read_item(input, "Message").map(|item| message(&item)))
}

/// Writes each literal of a story where its place declares its type as
/// that type: see `alchemy_domain_test::story::story`.
#[proc_macro_attribute]
pub fn story(args: TokenStream, item: TokenStream) -> TokenStream {
    story::story(args.into(), item.into()).into()
}

fn emit(code: Result<String, String>) -> TokenStream {
    let code = match code {
        Ok(code) => code,
        Err(message) => format!("::core::compile_error!({message:?});"),
    };
    code.parse().expect("the derive writes valid Rust")
}

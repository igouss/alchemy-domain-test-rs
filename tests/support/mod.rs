//! A small bank: the model the tests tell stories about.
//! Laid out by the conventions in the README: one block per file, one folder per subdomain.
#![allow(dead_code, unused_imports, clippy::enum_variant_names)]

pub mod account;
pub mod transfer;

mod bank_model;
mod current_actor_context;

pub use account::*;
pub use bank_model::*;
pub use current_actor_context::*;
pub use transfer::*;

use alchemy_domain_test::Story;

pub fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

//! What is stored, and how it changes after the fact: rewrites, compactions,
//! closing the books, and the vault.

#[path = "../support/opened.rs"]
mod opened;
mod rewrites;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod vault;

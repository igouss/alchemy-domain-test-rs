//! Rules and their verification: decisions across aggregates, enforced
//! invariants, relations, upstream's Verify tests, and a service behind a driver.

mod decisions;
mod enforced_invariants;
mod preamble;
#[path = "../support/printed.rs"]
mod printed;
mod relations;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod todo;
#[path = "../support/transfers.rs"]
mod transfers;
mod upstream;

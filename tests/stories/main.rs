//! The story runner: steps, the orders of concurrent work, how a failure
//! reads, stories on drivers, and what `#[story]` and `#[derive(Message)]` write.

mod failures;
mod later;
mod literals;
mod messages;
#[path = "../support/opened.rs"]
mod opened;
mod orders;
#[path = "../support/printed.rs"]
mod printed;
mod rules;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod specs;
mod story;
mod tags;

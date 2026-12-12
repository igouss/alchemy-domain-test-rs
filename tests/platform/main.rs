//! A model outside a story: run by a host, defined at run time by name,
//! and observed by telemetry.

mod dynamic;
mod host;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod telemetry;

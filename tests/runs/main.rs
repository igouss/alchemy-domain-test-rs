//! What happens as a model runs: sagas and their compensations, scheduled
//! commands, conflicts, fresh runs, command ids, envelopes, keyed policies and
//! the turn a waiting run holds.

mod batches;
mod command_ids;
mod commit_time;
mod conflicts;
mod envelopes;
mod fresh_runs;
mod keyed_policies;
mod provided_services;
mod saga_compensations;
mod saga_interrupts;
mod saga_runs;
mod schedules;
#[path = "../support/snapshot.rs"]
mod snapshot;
mod turns;

//! What a client of the model asks of it, from a policy's or a saga's
//! [`Effects`](crate::effects::Effects), a story's step or a host's embedder:
//! each asks through these, and only the ids, the flow and the span it asks
//! in are its own.

mod queries;
mod reads;
mod sagas;
mod schedules;

pub(crate) use queries::{Asking, ask};
pub(crate) use reads::{Judging, ReadOf, judge};
pub(crate) use sagas::{Starting, start};
pub(crate) use schedules::{Scheduling, Unschedulable, schedule, unschedule};

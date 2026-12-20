//! The erased layer: one model of erased values that the runtime, the story runner and `Verify`
//! work on. A typed model lowers into it; the JavaScript binding builds a model defined at run
//! time in it directly.

mod aggregate;
#[cfg(feature = "wasm")]
mod binding;
mod decision;
mod declared;
mod fault;
mod key;
mod model;
mod policy;
mod projection;
mod query;
mod read;
mod rewrite;
mod saga;
mod time;
mod val;
mod view;

pub(crate) use aggregate::{AggregateSpec, CommandSpec, StepVal, TransitionSpec};
pub(crate) use aggregate::{UndeclaredEvent, Unstorable};
pub(crate) use decision::{DecisionSpec, ReadsVal, RecordedOutcome, SlotVal};
pub(crate) use declared::{Tags, UndeclaredDecision, UnreadRecord};
pub use fault::Fault;
pub(crate) use key::Key;
pub(crate) use model::{ModelSpec, Related};
pub(crate) use policy::{PolicyHandler, PolicySourceSpec, PolicySpec, Reaction, TriggerVal};
pub(crate) use projection::{
    EntryVal, Handed, Handled, InputVal, ProjectionHandler, ProjectionSourceSpec, ProjectionSpec,
    RewrittenVal, Stopped, StreamDef, StreamSpec, each,
};
pub(crate) use query::{
    AnswerPage, BuiltQuery, PageSizes, PageVal, PagedQueryHandler, QueryHandler, QuerySpec, Wait,
    WaitKind,
};
pub(crate) use read::{ReadGuard, Validate, ValidatedRead};
pub(crate) use rewrite::{BatchVal, CompactionHandler, CompactionSpec, Listing, RewriteSpec};
pub(crate) use saga::{
    OperationAdapter, OperationKey, OperationRef, SagaHandler, SagaRun, SagaSpec,
};
pub(crate) use time::Advance;
pub(crate) use val::Val;
pub(crate) use view::{DeliveryVal, FoldVal, ViewDef, ViewSourceSpec, ViewSpec};

pub(crate) use crate::runtime::EmissionVal;
pub(crate) use crate::story::report::Halt;

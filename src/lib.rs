//! Given / when / then stories and rule verification for event-sourced domain
//! models: a Rust port of the testing framework of `@alchemy.run/domain`.
//!
//! Declare a model from [`Aggregate`]s, [`Command`]s, [`View`]s, [`Policy`]s
//! and [`Saga`]s, then specify its behaviour with a [`Story`] and state what
//! must always hold as rules that [`Verify`] searches for a way to break.

#![allow(clippy::type_complexity, clippy::result_large_err)]

mod domain;
mod model;
mod runtime;
mod story;
mod time;
mod value;
mod verify;

pub use domain::{
    Aggregate, Command, Cx, Folds, Handles, Invariant, Operation, Policy, Receipt, Ref, Saga,
    SagaStatus, Services, Signal, Transition, Trigger, View,
};
pub use model::{DefinitionError, Model, ModelBuilder, World};
pub use runtime::Effects;
pub use story::{
    After, Expected, Scenario, Sent, StepReport, StepStatus, Story, StoryFailure, any_order,
    in_order,
};
pub use time::{ClockAt, Timestamp};
pub use value::{Message, Never};
pub use verify::{Action, NotVerified, Report, Rule, RuleKind, Standing, Verify, act};

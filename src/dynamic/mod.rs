//! The dynamic layer: one model of erased values that the runtime, the story
//! runner and `Verify` work on. A typed model (traits over Rust types)
//! lowers into it; a model defined at run time (by a binding to another
//! language) is built in it directly.
//!
//! Values are [`Val`]s, blocks are named by [`Name`]s, streams are
//! [`StreamRef`]s, and a host callback that fails returns a [`Fault`].
//!
//! # Names
//!
//! One rule names what this layer holds, so that a name says what part it
//! plays, and which typed item it is the erased side of:
//!
//! - `*Spec`: a block as a model declares it, built once and shared by
//!   every run: [`ModelSpec`], [`AggregateSpec`], [`CommandSpec`],
//!   [`ViewSpec`], [`PolicySpec`], [`QuerySpec`], [`SagaSpec`], ...
//! - `*Val`: an erased value, named for the typed one it stands for:
//!   [`Val`] for any message, [`InputVal`] for a projection's
//!   [`Input`](crate::projection::Input), [`FoldVal`] for a view's
//!   [`Fold`](crate::view::Fold), [`TriggerVal`], [`EntryVal`],
//!   [`EmissionVal`], [`SlotVal`], [`ReadsVal`], [`RewrittenVal`],
//!   [`BatchVal`], [`DeliveryVal`].
//! - `Dyn*`: the by-name face of a typed builder: [`DynStory`] of a
//!   [`Story`](crate::story::Story).
//!   [`InMemory`](crate::driver::InMemory),
//!   [`Effects`](crate::effects::Effects) and [`Host`](crate::host::Host)
//!   take names in methods of their own (`stub_operation`, `send_val`,
//!   `state_on`, ...).
//! - `*Handler` and `Build*`: what one run holds of a block
//!   ([`PolicyHandler`], [`ProjectionHandler`], [`SagaHandler`],
//!   [`QueryHandler`], [`CompactionHandler`]), and the factory its spec
//!   keeps to build one per run ([`BuildPolicy`], [`BuildProjection`], ...).
//! - `*Ref`: a name for one thing: [`StreamRef`] an instance's stream,
//!   [`OperationRef`] an external operation. A `*Key` names a block or a
//!   service by its Rust type or its name: [`Key`], [`ServiceKey`].
//! - A callback is named for its job, as the typed method it lowers is:
//!   [`Decide`], [`Evolve`], [`Holds`], [`Reply`], [`KeysOf`],
//!   [`FoldInto`], [`Emit`], [`ReactsTo`], [`Deletes`], [`AnswerPage`];
//!   and a
//!   future for what is running: [`Reaction`], [`SagaRun`].
//!
//! A model built here, and a story of it (docs/models-defined-at-run-time.md
//! shows the same):
//!
//! ```
//! use alchemy_domain_test::dynamic::{
//!     AggregateSpec, Check, CommandSpec, DynStory, Fault, ModelSpec, StreamRef, Val,
//! };
//! use alchemy_domain_test::driver::InMemory;
//! use alchemy_domain_test::message::{Exit, Message};
//! use alchemy_domain_test::story::story;
//!
//! #[story]
//! fn main() {
//!     /// The values the host hands over. A binding wraps its language's values;
//!     /// here one enum stands in for them, tagged by its variant.
//!     #[derive(Clone, Debug, PartialEq, Message)]
//!     enum Value {
//!         Deposit { account: String, amount: i64 },
//!         Deposited { amount: i64 },
//!         Balance { balance: i64 },
//!         TooLarge,
//!     }
//!
//!     fn value(val: &Val) -> Result<&Value, Fault> {
//!         val.downcast_ref::<Value>().ok_or_else(|| Fault::new("not a Value"))
//!     }
//!
//!     let deposit = CommandSpec::new(
//!         "Deposit",
//!         // The instance it is for.
//!         |command: &Val| match value(command)? {
//!             Value::Deposit { account, .. } => Ok(account.clone()),
//!             other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
//!         },
//!         // Its events, or its rejection.
//!         |_: &Val, command: &Val, _: &_| match value(command)? {
//!             Value::Deposit { amount, .. } if *amount > 10_000 => Ok(Exit::Failure(Val::new(Value::TooLarge))),
//!             Value::Deposit { amount, .. } => Ok(Exit::Success(vec![Val::new(Value::Deposited { amount: *amount })])),
//!             other => Err(Fault::new(format!("{other:?} is not a Deposit"))),
//!         },
//!         // Its reply, from the state after it and its events.
//!         |state: &Val, _: &[Val], _: &Val| Ok(state.clone()),
//!     );
//!     let bank = ModelSpec::new("Bank")
//!         .aggregate(
//!             AggregateSpec::new(
//!                 "Account",
//!                 Val::new(Value::Balance { balance: 0 }),
//!                 |state: &mut Val, event: &Val, _: &_| {
//!                     let Value::Deposited { amount } = value(event)? else {
//!                         return Err(Fault::new("not an event of Account"));
//!                     };
//!                     let amount = *amount;
//!                     match state.make_mut::<Value>() {
//!                         Some(Value::Balance { balance }) => *balance += amount,
//!                         _ => return Err(Fault::new("not the state of Account")),
//!                     }
//!                     Ok(())
//!                 },
//!             )
//!             .events(["Deposited"])
//!             .command(deposit),
//!         )
//!         .build()
//!         .expect("the bank is well defined");
//!
//!     let account = StreamRef::aggregate("Account", "a-1");
//!     let deposit = |amount| Val::new(Value::Deposit { account: "a-1", amount });
//!     DynStory::new()
//!         .when(deposit(100))
//!         .then(&account, [Val::new(Value::Deposited { amount: 100 })])
//!         .replied(Val::new(Value::Balance { balance: 100 }))
//!         .when(deposit(20_000))
//!         .rejected(Val::new(Value::TooLarge))
//!         .state(&account, Check::equals(Val::new(Value::Balance { balance: 100 })))
//!         .outcome_on(&InMemory::new(bank))
//!         .expect("the story passes");
//! }
//! ```

mod aggregate;
mod decision;
mod declared;
mod effects;
mod fault;
mod key;
mod model;
mod name;
mod policy;
mod projection;
mod query;
mod read;
mod rewrite;
mod saga;
mod stream;
mod time;
mod val;
mod view;

pub use aggregate::{
    AggregateSpec, CommandSpec, Decide, Evolve, Holds, HoldsStep, Reply, RuleSpec, StepVal, Target,
    TransitionSpec,
};
pub(crate) use aggregate::{UndeclaredEvent, Unstorable};
pub use decision::{DecideAcross, DecisionSpec, ReadsOf, ReadsVal, ReplyAcross, SlotVal};
pub(crate) use decision::{Log, Recorded};
pub(crate) use declared::{Tags, UndeclaredDecision, UnreadRecord};
pub use fault::Fault;
pub use key::{Key, ServiceKey};
pub use model::ModelSpec;
pub use name::Name;
pub use policy::{
    BuildPolicy, PolicyHandler, PolicySourceSpec, PolicySpec, Reaction, ReactsTo, TriggerKeys,
    TriggerVal,
};
pub use projection::{
    BuildProjection, EntryVal, InputVal, ProjectionHandler, ProjectionSourceSpec, ProjectionSpec,
    Rewriter, RewrittenVal, StreamSpec,
};
pub(crate) use query::BuiltQuery;
pub use query::{
    AnswerPage, BuildPagedQuery, BuildQuery, PageVal, PagedQueryHandler, QueryHandler, QuerySpec,
    Wait,
};
pub use read::{BuildValidator, ReadGuard, ReadMode, ReadRequest, Validate};
pub(crate) use rewrite::Listing;
pub use rewrite::{
    BatchVal, BuildCompaction, CompactionHandler, CompactionSpec, Deletes, RewriteEvent,
    RewriteSpec,
};
pub(crate) use saga::OperationKey;
pub use saga::{
    BuildSaga, OperationAdapter, OperationRef, OperationSpec, RunCause, SagaHandler, SagaRun,
    SagaSpec,
};
pub use stream::{Origin, StreamRef};
pub use time::{Advance, ClockAt};
pub use val::Val;
pub use view::{DeliveryVal, Emit, FoldInto, FoldVal, KeysOf, ViewSourceSpec, ViewSpec};

pub use crate::runtime::EmissionVal;
pub use crate::story::dialect::{Dialect, Ended, RustDialect, Term};
pub use crate::story::dyn_story::DynStory;
pub use crate::story::report::Halt;
pub use crate::story::step::Check;

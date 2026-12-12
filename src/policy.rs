//! Policies: "whenever this happens, do that". A [`Policy`] lists its
//! sources (a [`PolicySources`]) and [`Reacts`] to each one's events, given
//! a [`Trigger`] each time, acting through its [`Effects`].

use crate::aggregate::Ref;
use crate::block::Block;
use crate::block::Name;
use crate::dynamic::{
    Fault, PolicyHandler, PolicySourceSpec, PolicySpec, Reaction, TriggerVal, Val,
};
use crate::effects::Effects;
use crate::message::typed;
use crate::resources::Resources;
use crate::runtime::die;
use crate::time::Timestamp;
use crate::view::{Source, To, parts};
use std::fmt;
use std::future::Future;
use std::rc::Rc;

/// What a policy is given for each event it reacts to.
pub struct Trigger<S: Source> {
    /// The key the policy got it under: the source's id, unless the policy
    /// says otherwise ([`Reacts::keys`]).
    pub key: String,
    /// The route that brought it to the key, if the policy named one.
    pub route: Option<Name>,
    /// The instance the event was recorded on, or the view key that emitted it.
    pub source: Ref<S>,
    /// The event reacted to, as its source recorded or emitted it.
    pub event: S::Event,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: S::State,
    /// The event's number on its stream (or its view key), from 1.
    pub seq: u64,
    /// When it was recorded.
    pub at: Timestamp,
    /// The id of the command that recorded it (or that the view key
    /// emitting it folded).
    pub command_id: String,
    /// The flow it belongs to: see [`Envelope::correlation_id`](crate::aggregate::Envelope::correlation_id).
    pub correlation_id: String,
}

impl<S: Source> Clone for Trigger<S> {
    fn clone(&self) -> Self {
        Trigger {
            key: self.key.clone(),
            route: self.route.clone(),
            source: self.source.clone(),
            event: self.event.clone(),
            state: self.state.clone(),
            seq: self.seq,
            at: self.at,
            command_id: self.command_id.clone(),
            correlation_id: self.correlation_id.clone(),
        }
    }
}
impl<S: Source> fmt::Debug for Trigger<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trigger")
            .field("key", &self.key)
            .field("route", &self.route)
            .field("source", &self.source)
            .field("event", &self.event)
            .field("state", &self.state)
            .field("seq", &self.seq)
            .field("at", &self.at)
            .field("command_id", &self.command_id)
            .field("correlation_id", &self.correlation_id)
            .finish()
    }
}

/// Declares a [`Policy`](trait@Policy) as `#[policy(..)]` says: the
/// `sources` it reacts to, and its `name`, the type's unless it says, as
/// its [`Block`]. What it holds is its fields, as any struct's.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::Account;
/// /// Sees every account's events, and does nothing.
/// #[derive(Debug, Policy)]
/// #[policy(sources(Account))]
/// struct Watch;
///
/// impl Reacts<Account> for Watch {
///     async fn react(&self, _: Effects, _: Trigger<Account>) {}
/// }
///
/// Model::builder("Bank").aggregate(Account).policy(|_| Watch);
/// ```
///
/// Its sources are a list, each a type:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::Account;
/// #[derive(Debug, Policy)]
/// #[policy(sources = Account)]
/// struct Watch;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Policy;

/// "Whenever this happens, do that." It runs after the event commits, in
/// order per key (its source instance, unless [`Reacts::keys`] says
/// otherwise), and acts by sending commands, calling external systems and
/// starting sagas. It handles every failure itself.
///
/// It lists its sources in [`sources`](Self::sources) and implements
/// [`Reacts`] for each: aggregates, or views' emitted events
/// ([`Emitted`](crate::view::Emitted)). Its sources share one key space: triggers
/// for one key run one at a time, whichever source they come from (upstream's
/// policy `from` with several sources and a `key`). History (a story's
/// `given`) never reaches it.
///
/// A model registers it with a factory
/// ([`ModelBuilder::policy`](crate::model::ModelBuilder::policy)): each run of
/// the model reacts with a value of its own. Nothing names a policy, so its
/// type is its implementation, and what it holds is a field.
///
/// [`#[derive(Policy)]`](macro@Policy) declares it from its sources.
pub trait Policy: Block + Sized + 'static {
    /// The sources it reacts to, each one it implements [`Reacts`] for:
    /// `sources.from::<Account>()`. Read once, as the model is declared:
    /// what a policy reacts to is a fact of its type, not of a value.
    fn sources(sources: &mut PolicySources<Self>);
}

/// How a policy reacts to one source's events.
pub trait Reacts<S: Source>: Policy {
    /// The events it reacts to: every one, unless said otherwise.
    fn reacts_to(_event: &S::Event) -> bool {
        true
    }

    /// Which keys (and routes) a trigger goes to: upstream's `key` and
    /// `keyOf` (Policy.ts). Triggers for one key run in order, one at a
    /// time, each with its key and route on the `Trigger`; a trigger with no
    /// key runs nowhere. By default the key is the source's id.
    fn keys(trigger: &Trigger<S>) -> Vec<To> {
        vec![To::key(trigger.source.id())]
    }

    /// Do what the policy does for one trigger, through `cx`: send commands, call
    /// operations, start and signal sagas. Triggers of one key run one at a time.
    fn react(&self, cx: Effects, trigger: Trigger<S>) -> impl Future<Output = ()>;
}

/// A trigger of `S`, from the one the runtime hands a policy.
fn trigger_of<S: Source>(trigger: &TriggerVal) -> Result<Trigger<S>, Fault> {
    let (event, state) = parts::<S>(&trigger.event, &trigger.state)?;
    let envelope = trigger.envelope.envelope();
    Ok(Trigger {
        key: trigger.key.clone(),
        route: trigger.route.clone(),
        source: Ref::new(trigger.source.key()),
        event: event.clone(),
        state: state.clone(),
        seq: envelope.seq,
        at: envelope.at(),
        command_id: envelope.command_id.to_string(),
        correlation_id: envelope.correlation_id.to_string(),
    })
}

/// How a policy of type `P` reacts to a trigger of one of its sources.
type ReactOn<P> = fn(&Rc<P>, Effects, TriggerVal) -> Reaction;

/// How a policy reacts to a trigger of `S`.
fn react_on<P: Reacts<S>, S: Source>(policy: &Rc<P>, cx: Effects, trigger: TriggerVal) -> Reaction {
    let policy = policy.clone();
    Box::pin(async move {
        match trigger_of::<S>(&trigger) {
            Ok(trigger) => Reacts::<S>::react(&*policy, cx, trigger).await,
            Err(fault) => die(cx.runtime(), fault.to_string()).await,
        }
    })
}

/// The sources a policy reacts to, as its [`Policy::sources`] lists them.
#[derive(Debug)]
pub struct PolicySources<P: Policy> {
    sources: Vec<PolicySourceSpec>,
    on: Vec<ReactOn<P>>,
}

impl<P: Policy> PolicySources<P> {
    /// A source it reacts to: an aggregate, or a view's emitted events.
    pub fn from<S: Source>(&mut self) -> &mut Self
    where
        P: Reacts<S>,
    {
        let spec = PolicySourceSpec::new(S::origin())
            .reacts(|event: &Val| Ok(<P as Reacts<S>>::reacts_to(typed(event, "an event")?)))
            .keys(|trigger: &TriggerVal| Ok(<P as Reacts<S>>::keys(&trigger_of::<S>(trigger)?)));
        self.sources.push(PolicySourceSpec { ty: Some(S::block_type()), ..spec });
        self.on.push(react_on::<P, S>);
        self
    }
}

/// A policy each run builds afresh with `make`, lowered. A source listed
/// twice is the model's problem, as hosting finds it in any policy.
pub(crate) fn policy_spec<P: Policy>(make: impl Fn(&mut Resources) -> P + 'static) -> PolicySpec {
    let mut sources = PolicySources { sources: Vec::new(), on: Vec::new() };
    P::sources(&mut sources);
    let on: Rc<[ReactOn<P>]> = sources.on.into();
    PolicySpec {
        sources: sources.sources,
        ..PolicySpec::new(Name::of_static(P::NAME), move |resources| {
            let policy = Rc::new(make(resources));
            let on = on.clone();
            let handler: PolicyHandler =
                Rc::new(move |source, cx, trigger| (on[source])(&policy, cx, trigger));
            Ok(handler)
        })
    }
}

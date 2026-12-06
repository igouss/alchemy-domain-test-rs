//! Policies: "whenever this happens, do that". A [`Policy`] lists its
//! sources (a [`PolicySources`]) and [`Reacts`] to each one's events, given
//! a [`Trigger`] each time, acting through its [`Effects`].

pub(crate) mod lower;

use crate::aggregate::Ref;
use crate::dynamic::Name;
use crate::effects::Effects;
use crate::model::PolicySources;
use crate::time::Timestamp;
use crate::view::{Source, To};
use std::fmt;
use std::future::Future;

/// What a policy is given for each event it reacts to.
pub struct Trigger<S: Source> {
    /// The key the policy got it under: the source's id, unless the policy
    /// says otherwise ([`Reacts::keys`]).
    pub key: String,
    /// The route that brought it to the key, if the policy named one.
    pub route: Option<Name>,
    /// The instance the event was recorded on, or the view key that emitted it.
    pub source: Ref<S>,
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
/// ([`ModelBuilder::policy_with`](crate::model::ModelBuilder::policy_with), or
/// [`policy`](crate::model::ModelBuilder::policy) for a `Default` one): each run
/// of the model reacts with a value of its own.
pub trait Policy: Sized + 'static {
    const NAME: &'static str;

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

    fn react(&self, cx: Effects, trigger: Trigger<S>) -> impl Future<Output = ()>;
}

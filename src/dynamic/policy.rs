//! Policies: "whenever this happens, do that", run after an event commits.

use super::{Fault, Tags, Val};
use crate::aggregate::EnvelopeBuf;
use crate::block::{Name, Origin, StreamRef};
use crate::resources::Resources;
use crate::runtime::Effects;
use crate::view::To;
use std::any::TypeId;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

/// What a policy is given for each event it reacts to.
#[derive(Clone, Debug)]
pub(crate) struct TriggerVal {
    /// The key it got the event under: the source's id, unless the policy
    /// keys it otherwise.
    pub key: String,
    /// The route that brought it to the key, if the policy named one.
    pub route: Option<Name>,
    /// The instance (or the view key) the event came from.
    pub source: StreamRef,
    /// The event reacted to, as its source recorded or emitted it.
    pub event: Val,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: Val,
    /// Where it was recorded: on the instance, or the view key that emitted
    /// it (whose command is the one it folded).
    pub envelope: EnvelopeBuf,
}

impl TriggerVal {}

/// A reaction running: it acts through its [`Effects`].
pub(crate) type Reaction = Pin<Box<dyn Future<Output = ()>>>;
/// A policy as one run holds it: its reaction to a trigger of its source at an index.
pub(crate) type PolicyHandler = Rc<dyn Fn(usize, Effects, TriggerVal) -> Reaction>;
/// Builds a policy's handler for one run, over the run's resources.
pub(crate) type BuildPolicy = Rc<dyn Fn(&mut Resources) -> Result<PolicyHandler, Fault>>;
/// Whether a policy reacts to an event.
pub(crate) type ReactsTo = Rc<dyn Fn(&Val) -> Result<bool, Fault>>;
/// The keys (and routes) a trigger goes to.
pub(crate) type TriggerKeys = Rc<dyn Fn(&TriggerVal) -> Result<Vec<To>, Fault>>;

/// One source a policy reacts to: which events, and the keys each goes to.
#[derive(Clone)]
pub(crate) struct PolicySourceSpec {
    pub(crate) origin: Origin,
    /// The Rust type of the source it was lowered from.
    pub(crate) ty: Option<TypeId>,
    /// The events it reacts to, by tag; `reacts` may pass over some of them.
    pub(crate) on: Tags,
    pub(crate) reacts: ReactsTo,
    pub(crate) keys: TriggerKeys,
}

impl std::fmt::Debug for PolicySourceSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolicySourceSpec").field("origin", &self.origin).finish_non_exhaustive()
    }
}

impl PolicySourceSpec {
    /// A source it reacts to: every event, keyed by the source's id, unless
    /// said otherwise.
    #[must_use]
    pub(crate) fn new(origin: Origin) -> PolicySourceSpec {
        PolicySourceSpec {
            origin,
            ty: None,
            on: Tags::Any,
            reacts: Rc::new(|_: &Val| Ok(true)),
            keys: Rc::new(|trigger: &TriggerVal| Ok(vec![To::key(trigger.source.key())])),
        }
    }

    /// Which of the events it reacts to it takes.
    #[must_use]
    pub(crate) fn reacts(
        mut self,
        reacts: impl Fn(&Val) -> Result<bool, Fault> + 'static,
    ) -> PolicySourceSpec {
        self.reacts = Rc::new(reacts);
        self
    }

    /// The keys (and routes) a trigger goes to: triggers for one key run in
    /// order, one at a time.
    #[must_use]
    pub(crate) fn keys(
        mut self,
        keys: impl Fn(&TriggerVal) -> Result<Vec<To>, Fault> + 'static,
    ) -> PolicySourceSpec {
        self.keys = Rc::new(keys);
        self
    }
}

/// A policy: its name, the sources it reacts to, and how each run builds
/// its handler.
#[derive(Clone)]
pub(crate) struct PolicySpec {
    pub(crate) name: Name,
    pub(crate) sources: Vec<PolicySourceSpec>,
    pub(crate) build: BuildPolicy,
}

impl std::fmt::Debug for PolicySpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PolicySpec")
            .field("name", &self.name)
            .field("sources", &self.sources)
            .finish_non_exhaustive()
    }
}

impl PolicySpec {
    /// A policy named `name`, whose handler each run builds with `build`.
    pub(crate) fn new(
        name: impl Into<Name>,
        build: impl Fn(&mut Resources) -> Result<PolicyHandler, Fault> + 'static,
    ) -> PolicySpec {
        PolicySpec { name: name.into(), sources: Vec::new(), build: Rc::new(build) }
    }
}

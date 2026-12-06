//! A policy's typed lowering: the [`PolicySpec`] a [`Policy`] is held as,
//! and the [`PolicySources`] it lists its sources in.

use crate::aggregate::Ref;
use crate::definition::{Consumer, DefinitionProblem};
use crate::dynamic::{
    Fault, Name, PolicyHandler, PolicySourceSpec, PolicySpec, Reaction, TriggerVal, Val,
};
use crate::message::typed;
use crate::resources::Resources;
use crate::runtime::{Effects, die};
use crate::view::Source;
use crate::view::lower::parts;
use std::rc::Rc;

use super::{Policy, Reacts, Trigger};

/// A trigger of `S`, from the one the runtime hands a policy.
fn trigger_of<S: Source>(trigger: &TriggerVal) -> Result<Trigger<S>, Fault> {
    let (event, state) = parts::<S>(&trigger.event, &trigger.state)?;
    Ok(Trigger {
        key: trigger.key.clone(),
        route: trigger.route.clone(),
        source: Ref::new(trigger.source.key()),
        event: event.clone(),
        state: state.clone(),
        seq: trigger.seq,
        at: trigger.at,
        command_id: trigger.command_id.clone(),
        correlation_id: trigger.correlation_id.clone(),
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
            Err(fault) => die(&cx.runtime(), fault.to_string()).await,
        }
    })
}

/// The sources a policy reacts to, as its [`Policy::sources`] lists them.
pub struct PolicySources<P: Policy> {
    name: Name,
    sources: Vec<PolicySourceSpec>,
    on: Vec<ReactOn<P>>,
    problems: Vec<DefinitionProblem>,
}

impl<P: Policy> PolicySources<P> {
    /// A source it reacts to: an aggregate, or a view's emitted events.
    pub fn from<S: Source>(&mut self) -> &mut Self
    where
        P: Reacts<S>,
    {
        let origin = S::origin();
        if self.sources.iter().any(|other| other.origin == origin) {
            self.problems.push(DefinitionProblem::SourceTwice {
                consumer: Consumer::Policy(self.name.clone()),
                origin,
            });
            return self;
        }
        let spec = PolicySourceSpec::new(origin)
            .reacts(|event: &Val| Ok(<P as Reacts<S>>::reacts_to(typed(event, "an event")?)))
            .keys(|trigger: &TriggerVal| Ok(<P as Reacts<S>>::keys(&trigger_of::<S>(trigger)?)));
        self.sources.push(PolicySourceSpec {
            ty: Some(S::block_type()),
            ..spec
        });
        self.on.push(react_on::<P, S>);
        self
    }
}

/// A policy each run builds afresh with `make`, lowered: its spec, and the
/// problems in the list of its sources.
pub(crate) fn policy_spec<P: Policy>(
    make: impl Fn(&mut Resources) -> P + 'static,
) -> (PolicySpec, Vec<DefinitionProblem>) {
    let name = Name::of_static(P::NAME);
    let mut sources = PolicySources {
        name: name.clone(),
        sources: Vec::new(),
        on: Vec::new(),
        problems: Vec::new(),
    };
    P::sources(&mut sources);
    let on: Rc<[ReactOn<P>]> = sources.on.into();
    let policy = PolicySpec {
        sources: sources.sources,
        ..PolicySpec::new(name, move |resources| {
            let policy = Rc::new(make(resources));
            let on = on.clone();
            let handler: PolicyHandler =
                Rc::new(move |source, cx, trigger| (on[source])(&policy, cx, trigger));
            Ok(handler)
        })
    };
    (policy, sources.problems)
}

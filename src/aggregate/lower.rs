//! An aggregate's typed lowering: the [`AggregateSpec`] an [`Aggregate`]
//! is held as, and its state read back.

use crate::dynamic::{AggregateSpec, Fault, Key, Name, Val};
use crate::message::typed;
use crate::runtime::Inner;
use std::any::TypeId;

use super::{Aggregate, Envelope, Ref, command_specs};

/// An aggregate, lowered: its initial state, its fold, its rules and the
/// commands it decides.
pub(crate) fn aggregate_spec<A: Aggregate>() -> AggregateSpec {
    let mut spec = AggregateSpec::new(
        Name::of_static(A::NAME),
        Val::new(A::State::default()),
        |state: &mut Val, event: &Val, envelope: &Envelope<'_>| {
            let event = typed::<A::Event>(event, "an event")?;
            let state = state.make_mut::<A::State>().ok_or_else(|| {
                Fault::new(format!("an instance of {} holds another state", A::NAME))
            })?;
            *state = A::evolve(std::mem::take(state), event, envelope);
            Ok(())
        },
    );
    for rule in A::invariants() {
        let holds = rule.holds;
        spec = spec.invariant(Name::of_static(rule.name), move |state: &Val| {
            Ok(holds(typed::<A::State>(state, "a state")?))
        });
    }
    for rule in A::transitions() {
        let holds = rule.holds;
        spec = spec.transition(
            Name::of_static(rule.name),
            move |before: &Val, after: &Val| {
                Ok(holds(
                    typed::<A::State>(before, "a state")?,
                    typed::<A::State>(after, "a state")?,
                ))
            },
        );
    }
    AggregateSpec {
        ty: Some(TypeId::of::<A>()),
        commands: command_specs::<A>(),
        ..spec
    }
}

/// One instance's state, as `A`'s: the initial state when it recorded
/// nothing, or when the model's aggregate of `A`'s name is not `A`.
pub(crate) fn state_of<A: Aggregate>(inner: &Inner, instance: &Ref<A>) -> A::State {
    inner
        .model
        .aggregate_of(A::NAME, &Key::of::<A>())
        .ok()
        .and_then(|aggregate| {
            inner
                .instance(aggregate, instance.id())
                .and_then(|found| found.state.downcast_ref::<A::State>().cloned())
        })
        .unwrap_or_default()
}

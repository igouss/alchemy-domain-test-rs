//! A view's typed lowering: the [`ViewSpec`] a [`View`] is held as, the
//! [`ViewSources`] it lists its sources in, and its values read back.

use crate::aggregate::Ref;
use crate::definition::{Consumer, DefinitionProblem};
use crate::dynamic::{DeliveryVal, Fault, FoldVal, Name, Val, ViewSourceSpec, ViewSpec};
use crate::message::typed;
use crate::runtime::EmissionVal;
use std::any::TypeId;
use std::marker::PhantomData;

use super::{Emission, Fold, Folds, Source, View};

/// A delivered event of `S` and the source's state after it, as `S`'s types.
pub(crate) fn parts<'v, S: Source>(
    event: &'v Val,
    state: &'v Val,
) -> Result<(&'v S::Event, &'v S::State), Fault> {
    Ok((typed(event, "an event")?, typed(state, "a source's state")?))
}

/// How a view `V` folds its source `S`, lowered into the source's spec.
fn view_source<V: Folds<S>, S: Source>() -> ViewSourceSpec {
    let spec = ViewSourceSpec::new(S::origin())
        .keys(|delivered: &DeliveryVal<'_>| {
            let (event, state) = parts::<S>(delivered.event, delivered.state)?;
            Ok(V::keys(&Ref::new(delivered.source.key()), event, state))
        })
        .fold(|state: &mut Val, folding: &FoldVal<'_>| {
            let (event, source_state) = parts::<S>(folding.event, folding.state)?;
            let source = Ref::new(folding.source.key());
            let fold = Fold {
                key: folding.key,
                route: folding.route,
                source: &source,
                event,
                state: source_state,
                seq: folding.seq,
                at: folding.at,
                command_id: folding.command_id,
                correlation_id: folding.correlation_id,
            };
            let state = state
                .make_mut::<V::State>()
                .ok_or_else(|| Fault::new(format!("a key of {} holds another state", V::NAME)))?;
            *state = V::fold(std::mem::take(state), &fold);
            Ok(())
        })
        .emit(|folding: &FoldVal<'_>, before: &Val, after: &Val| {
            let (event, source_state) = parts::<S>(folding.event, folding.state)?;
            let source = Ref::new(folding.source.key());
            let fold = Fold {
                key: folding.key,
                route: folding.route,
                source: &source,
                event,
                state: source_state,
                seq: folding.seq,
                at: folding.at,
                command_id: folding.command_id,
                correlation_id: folding.correlation_id,
            };
            let before = typed::<V::State>(before, "a view's state")?;
            let after = typed::<V::State>(after, "a view's state")?;
            Ok(V::emit(&fold, before, after)
                .into_iter()
                .map(Val::new)
                .collect())
        });
    ViewSourceSpec {
        ty: Some(S::block_type()),
        ..spec
    }
}

/// The sources a view folds, as its [`View::sources`] lists them.
pub struct ViewSources<V: View> {
    name: Name,
    sources: Vec<ViewSourceSpec>,
    problems: Vec<DefinitionProblem>,
    view: PhantomData<fn() -> V>,
}

impl<V: View> ViewSources<V> {
    /// A source it folds: an aggregate, or a view's emitted events.
    pub fn from<S: Source>(&mut self) -> &mut Self
    where
        V: Folds<S>,
    {
        let origin = S::origin();
        if self.sources.iter().any(|other| other.origin == origin) {
            self.problems.push(DefinitionProblem::SourceTwice {
                consumer: Consumer::View(self.name.clone()),
                origin,
            });
            return self;
        }
        self.sources.push(view_source::<V, S>());
        self
    }
}

/// A view, lowered: its spec, and the problems in the list of its sources.
pub(crate) fn view_spec<V: View>() -> (ViewSpec, Vec<DefinitionProblem>) {
    let name = Name::of_static(V::NAME);
    let mut sources = ViewSources {
        name: name.clone(),
        sources: Vec::new(),
        problems: Vec::new(),
        view: PhantomData,
    };
    V::sources(&mut sources);
    let view = ViewSpec {
        ty: Some(TypeId::of::<V>()),
        sources: sources.sources,
        ..ViewSpec::new(name).initial(Val::new(V::State::default()))
    };
    (view, sources.problems)
}

/// One emission of a key of `V`, as `V`'s types: none when it is not
/// (only the model's view of `V`'s name emits under it, of its types).
pub(crate) fn emission<V: View>(emitted: &EmissionVal) -> Option<Emission<V>> {
    Some(Emission {
        event: emitted.event.downcast_ref::<V::Event>()?.clone(),
        state: emitted.state.downcast_ref::<V::State>()?.clone(),
    })
}

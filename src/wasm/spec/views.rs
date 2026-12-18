use super::{keyed, source_state};
use crate::block::Origin;
use crate::dynamic::{DeliveryVal, Fault, FoldVal, Val, ViewSourceSpec, ViewSpec};
use crate::wasm::callbacks::{self, Folding};
use crate::wasm::def::ModelDef;
use crate::wasm::value::{JsVal, js_of};
use std::rc::Rc;

/// A view's spec: one source spec per source it folds. A view that folds no
/// source is not declared: nothing reaches it.
pub(super) fn view(def: &Rc<ModelDef>, v: usize) -> Option<ViewSpec> {
    let view = &def.views[v];
    if view.from.is_empty() {
        return None;
    }
    let initial = view.initial.clone().unwrap_or_else(JsVal::null);
    let mut spec = ViewSpec::new(view.name.clone()).initial(Val::new(initial));
    if let Some(tags) = &view.events {
        spec = spec.events(tags.clone());
    }
    for source in &view.from {
        spec = spec.source(view_source(def, v, source));
    }
    Some(spec)
}

/// One event of a view's source, as its callbacks see it.
fn folding<'a>(folding: &'a FoldVal<'a>) -> Result<Folding<'a>, Fault> {
    Ok(Folding {
        source: folding.source,
        key: folding.key,
        route: folding.route,
        event: js_of(folding.event, "an event")?,
        state: source_state(folding.source, folding.state)?,
        at: folding.envelope.at().millis(),
        envelope: callbacks::envelope_of(&folding.envelope)?,
    })
}

fn view_source(def: &Rc<ModelDef>, v: usize, source: &Origin) -> ViewSourceSpec {
    let keys = {
        let def = def.clone();
        move |delivered: &DeliveryVal<'_>| {
            let view = &def.views[v];
            callbacks::routed_keys(&view.name, view.key_of.as_ref(), &keyed(delivered)?)
        }
    };
    let fold = {
        let def = def.clone();
        move |state: &mut Val, folded: &FoldVal<'_>| {
            let next =
                callbacks::view_fold(&def, v, &folding(folded)?, js_of(state, "a view's state")?)?;
            *state = Val::new(next);
            Ok(())
        }
    };
    let emit = {
        let def = def.clone();
        move |folded: &FoldVal<'_>, before: &Val, after: &Val| {
            let emitted = callbacks::view_emit(
                &def,
                v,
                &folding(folded)?,
                js_of(before, "a view's state")?,
                js_of(after, "a view's state")?,
            )?;
            Ok(emitted.into_iter().map(Val::new).collect())
        }
    };
    let spec = ViewSourceSpec::new(source.clone()).keys(keys).fold(fold).emit(emit);
    // A view folds only the events it has a handler for, or declares.
    match def.views[v].on(source.name()) {
        Some(on) => spec.on(on),
        None => spec,
    }
}

//! A view's spec, with a source spec per source it folds.

use super::{keyed, source_state};
use crate::callbacks::{self, Folding};
use crate::def::{ModelDef, SourceDef};
use crate::value::{JsVal, js_of};
use alchemy_domain_test::dynamic::{DeliveryVal, Fault, FoldVal, Val, ViewSourceSpec, ViewSpec};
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
    for &source in &view.from {
        spec = spec.source(view_source(def, v, source));
    }
    Some(spec)
}

/// One event of a view's source, as its callbacks see it.
fn folding<'a>(source: SourceDef, folding: &'a FoldVal<'a>) -> Result<Folding<'a>, Fault> {
    Ok(Folding {
        source,
        id: folding.source.key(),
        key: folding.key,
        route: folding.route,
        event: js_of(folding.event, "an event")?,
        state: source_state(source, folding.state)?,
        at: folding.at.millis(),
        envelope: callbacks::delivered_envelope(
            folding.source,
            folding.seq,
            folding.at,
            folding.command_id,
            folding.correlation_id,
        ),
    })
}

fn view_source(def: &Rc<ModelDef>, v: usize, source: SourceDef) -> ViewSourceSpec {
    let keys = {
        let def = def.clone();
        move |delivered: &DeliveryVal<'_>| callbacks::view_keys(&def, v, &keyed(source, delivered)?)
    };
    let fold = {
        let def = def.clone();
        move |state: &mut Val, folded: &FoldVal<'_>| {
            let next = callbacks::view_fold(
                &def,
                v,
                &folding(source, folded)?,
                js_of(state, "a view's state")?,
            )?;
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
                &folding(source, folded)?,
                js_of(before, "a view's state")?,
                js_of(after, "a view's state")?,
            )?;
            Ok(emitted.into_iter().map(Val::new).collect())
        }
    };
    let spec = ViewSourceSpec::new(def.origin(source))
        .keys(keys)
        .fold(fold)
        .emit(emit);
    // A view folds only the events it has a handler for, or declares.
    match def.views[v].on(def.source_name(source)) {
        Some(on) => spec.on(on),
        None => spec,
    }
}

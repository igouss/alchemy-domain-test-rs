//! A rewrite's spec, and a compaction's with its handler in one run.

use crate::callbacks;
use crate::def::ModelDef;
use crate::run_handle::RunHandle;
use crate::value::js_of;
use alchemy_domain_test::aggregate::Envelope;
use alchemy_domain_test::dynamic::{
    BatchVal, CompactionHandler, CompactionSpec, Fault, RewriteSpec, Val,
};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::model::Resources;
use std::rc::Rc;

pub(super) fn rewrite(def: &Rc<ModelDef>, r: usize) -> RewriteSpec {
    let rewrite = &def.rewrites[r];
    let mut spec = RewriteSpec::new(
        rewrite.name.clone(),
        def.aggregates[rewrite.aggregate].name.clone(),
    );
    if rewrite.delete {
        spec = spec.deletes(|_: &Val| true);
    }
    if let Some(changes) = &rewrite.changes {
        spec = spec.changes(changes.clone());
    }
    // Without `events`, it keeps every event.
    if let Some(events) = rewrite.events.clone() {
        let def = def.clone();
        spec = spec.event(move |input: &Val, event: &Val, envelope: &Envelope<'_>| {
            let event = callbacks::rewrite_event(
                &def,
                r,
                &events,
                js_of(input, "a rewrite's input")?,
                js_of(event, "an event")?,
                envelope,
            )?;
            Ok(event.map(|event| event.map(Val::new)))
        });
    }
    spec
}

pub(super) fn compaction(def: &Rc<ModelDef>, c: usize) -> CompactionSpec {
    let compaction = &def.compactions[c];
    let build = {
        let def = def.clone();
        move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            Ok(Rc::new(JsCompaction {
                def: def.clone(),
                index: c,
                run,
            }) as Rc<dyn CompactionHandler>)
        }
    };
    CompactionSpec::new(
        compaction.name.clone(),
        def.aggregates[compaction.aggregate].name.clone(),
        build,
    )
}

/// One run's compaction: its callbacks, with what `build` made for the run.
struct JsCompaction {
    def: Rc<ModelDef>,
    index: usize,
    run: Rc<RunHandle>,
}

impl CompactionHandler for JsCompaction {
    fn rollup(&self, state: &Val, id: &str, version: u64) -> Result<Vec<Val>, Fault> {
        let events =
            callbacks::rollup(&self.def, self.index, js_of(state, "a state")?, id, version)?;
        Ok(events.into_iter().map(Val::new).collect())
    }

    fn archive(&self, batch: &BatchVal<'_>) -> Result<(), Defect> {
        let events = batch
            .events
            .iter()
            .map(|(event, envelope)| js_of(event, "an event").map(|event| (event, envelope)))
            .collect::<Result<Vec<_>, Fault>>()
            .map_err(|fault| Defect::new(fault.to_string()))?;
        callbacks::archive(
            &self.def,
            self.index,
            &self.run,
            batch.id,
            batch.stream,
            &events,
        )
    }
}

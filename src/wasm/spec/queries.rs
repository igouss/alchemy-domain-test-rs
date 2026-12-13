//! A query's spec: a single answer, or pages of rows.

use crate::dynamic::{AnswerPage, PageVal, PagedQueryHandler, QueryHandler, QuerySpec, Val};
use crate::message::Exit;
use crate::model::Resources;
use crate::query::{Ask, PageRequest};
use crate::wasm::callbacks;
use crate::wasm::def::ModelDef;
use crate::wasm::run_handle::RunHandle;
use crate::wasm::value::js_of;
use std::rc::Rc;

pub(super) fn query(def: &Rc<ModelDef>, q: usize) -> QuerySpec {
    def.queries[q].waits_for.iter().fold(handled(def, q), |spec, wait| spec.waits_for(wait.clone()))
}

/// A query's spec with its handler.
fn handled(def: &Rc<ModelDef>, q: usize) -> QuerySpec {
    let name = def.queries[q].name.clone();
    let def = def.clone();
    if !def.queries[q].paged {
        return QuerySpec::single(name, move |resources: &mut Resources| {
            let run = RunHandle::of(&def, resources)?;
            let def = def.clone();
            let handler: QueryHandler = Rc::new(move |input: &Val, ask: &Ask<'_>| {
                let input = js_of(input, "a query's input")?;
                Ok(callbacks::ask(&def, q, &run, input, None, ask)?.erased())
            });
            Ok(handler)
        });
    }
    QuerySpec::paged(name, move |resources: &mut Resources| {
        let run = RunHandle::of(&def, resources)?;
        let sizes = callbacks::take(&def, q, &run)?;
        let def = def.clone();
        let answer: AnswerPage = Rc::new(move |input: &Val, page: &PageRequest, ask: &Ask<'_>| {
            let input = js_of(input, "a query's input")?;
            Ok(match callbacks::ask(&def, q, &run, input, Some(page), ask)? {
                // A paged query answers a page of rows.
                Exit::Success(answer) => callbacks::page_of(&def, q, &answer)
                    .map_or_else(Exit::Die, |page| Exit::Success(PageVal::new(page))),
                Exit::Failure(rejection) => Exit::Failure(Val::new(rejection)),
                Exit::Die(defect) => Exit::Die(defect),
            })
        });
        Ok(PagedQueryHandler { sizes, answer })
    })
}

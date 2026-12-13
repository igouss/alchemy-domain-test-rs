//! Each run builds its handlers afresh: what a projection follows and a
//! paged query's page sizes are the handler's, per run.

use super::{
    Copier, Msg, copying_with, counter, diaries, diary, model, msg, score, sealed_note, waiting,
    wrote,
};
use crate::block::{Name, Origin};
use crate::driver::InMemory;
use crate::dynamic::{
    AnswerPage, Fault, Halt, PageSizes, PageVal, PagedQueryHandler, PolicyHandler,
    PolicySourceSpec, PolicySpec, QuerySpec, SagaSpec, Val,
};
use crate::message::Exit;
use crate::query::{Ask, Page, PageOptions, PageRequest};
use crate::story::DynStory;
use crate::story::step::Check;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn whether_a_projection_follows_a_rewrite_is_up_to_the_handler_each_run_builds() {
    // The first run's handler follows rewrites; the second run's does not.
    let runs = Rc::new(Cell::new(0));
    let built = runs.clone();
    let story = diaries(copying_with(move || {
        built.set(built.get() + 1);
        Copier { appends: sealed_note(), replaces: sealed_note(), follows: built.get() == 1 }
    }));
    let reworded = || {
        DynStory::new().given(&diary(), [wrote(sealed_note())]).rewrite(
            &diary(),
            "Reword",
            Val::unit(),
        )
    };
    reworded().outcome_on(&story).unwrap_or_else(|halt| panic!("{halt:?}"));
    // The second run's handlers refuse the model as they are built.
    let Err(Halt::Refused(refused)) = reworded().outcome_on(&story) else {
        panic!("the second run does not follow the rewrite");
    };
    assert_eq!(runs.get(), 2);
    assert_eq!(
        refused.to_string(),
        "the model Diaries is not well defined:\n  - Reword changes events Copier is given, and Copier has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
    );
}

/// Rows numbered from 1, a page at a time: the cursor is the last number of
/// the page.
fn numbered() -> AnswerPage {
    Rc::new(|_: &Val, page: &PageRequest, _: &Ask<'_>| {
        let from = match page.after.as_deref() {
            None => 0,
            Some(after) => after.parse::<i64>().map_err(|e| Fault::new(e.to_string()))?,
        };
        let entries: Vec<Msg> = (from + 1..=from + i64::from(page.take))
            .map(|n| Msg { tag: "Row", id: "", n })
            .collect();
        let cursor = entries.last().map(|row| row.n.to_string());
        Ok(Exit::Success(PageVal::new(Page { entries, cursor })))
    })
}

#[test]
fn a_paged_query_takes_the_page_sizes_each_run_builds_it_with() {
    // The first run's default page is one row, the second run's two; at most three.
    let runs = Rc::new(Cell::new(0));
    let built = runs.clone();
    let model = model()
        .query(QuerySpec::paged("Numbers", move |_| {
            built.set(built.get() + 1);
            Ok(PagedQueryHandler {
                sizes: PageSizes { default: built.get(), max: 3 },
                answer: numbered(),
            })
        }))
        .build()
        .expect("the model is well defined");
    let in_memory = InMemory::new(model).stub_operation(&score());
    let rows = |to: i64| (1..=to).map(|n| Check::equals(msg("Row", "", n)));
    for default in [1, 2] {
        DynStory::new()
            .query_rows::<Msg>("Numbers", Val::unit(), PageOptions::new(), rows(default))
            .query_rows::<Msg>("Numbers", Val::unit(), PageOptions::new().take(9), rows(3))
            .outcome_on(&in_memory)
            .unwrap_or_else(|halt| panic!("{halt:?}"));
    }
    assert_eq!(runs.get(), 2);
}

#[test]
fn a_policy_and_a_saga_are_built_once_for_each_run() {
    let (policies, sagas) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (policy_built, saga_built) = (policies.clone(), sagas.clone());
    let model = model()
        .policy(
            PolicySpec::new("Watching", move |_| {
                policy_built.set(policy_built.get() + 1);
                let quiet: PolicyHandler = Rc::new(|_, _, _| Box::pin(async {}));
                Ok(quiet)
            })
            .source(
                PolicySourceSpec::new(Origin::Aggregate(Name::from("Counter")))
                    .reacts(|event: &Val| Ok(event.tag() == "Noted")),
            ),
        )
        .saga(SagaSpec::new("Lingering", move |_| {
            saga_built.set(saga_built.get() + 1);
            Ok(waiting())
        }))
        .build()
        .expect("the model is well defined");
    let in_memory = InMemory::new(model).stub_operation(&score());
    for _ in 0..2 {
        DynStory::new()
            .when(msg("Note", "c-1", 1))
            .then(&counter(), [msg("Noted", "c-1", 1)])
            .when(msg("Note", "c-1", 2))
            .then(&counter(), [msg("Noted", "c-1", 2)])
            .outcome_on(&in_memory)
            .unwrap_or_else(|halt| panic!("{halt:?}"));
    }
    assert_eq!((policies.get(), sagas.get()), (2, 2));
}

//! Each run builds its handlers afresh: what a projection follows and a
//! paged query's page sizes are the handler's, per run.

use super::{Copier, Msg, copying_with, diaries, diary, model, msg, score, sealed_note, wrote};
use alchemy_domain_test::dynamic::{
    AnswerPage, Check, DynScenario, DynStory, Fault, Halt, PageVal, PagedQueryHandler, QuerySpec,
    Val,
};
use alchemy_domain_test::message::Exit;
use alchemy_domain_test::query::{Ask, Page, PageOptions, PageRequest, Take};
use alchemy_domain_test::story::Story;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn whether_a_projection_follows_a_rewrite_is_up_to_the_handler_each_run_builds() {
    // The first run's handler follows rewrites; the second run's does not.
    let runs = Rc::new(Cell::new(0));
    let built = runs.clone();
    let story = diaries(copying_with(move || {
        built.set(built.get() + 1);
        Copier {
            appends: sealed_note(),
            replaces: sealed_note(),
            follows: built.get() == 1,
        }
    }));
    let reworded = || {
        DynScenario::new()
            .given(&diary(), [wrote(sealed_note())])
            .rewrite(&diary(), "Reword", Val::unit())
    };
    reworded()
        .outcome(&story)
        .unwrap_or_else(|halt| panic!("{halt:?}"));
    // The second run's handlers refuse the model as they are built.
    let Err(Halt::Refused(refused)) = reworded().outcome(&story) else {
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
            Some(after) => after
                .parse::<i64>()
                .map_err(|e| Fault::new(e.to_string()))?,
        };
        let entries: Vec<Msg> = (from + 1..=from + i64::from(page.take))
            .map(|n| Msg {
                tag: "Row",
                id: "",
                n,
            })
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
                take: Take {
                    default: built.get(),
                    max: 3,
                },
                answer: numbered(),
            })
        }))
        .build()
        .expect("the model is well defined");
    let story = Story::new(model).stub_operation(&score());
    let rows = |to: i64| (1..=to).map(|n| Check::equals(msg("Row", "", n)));
    for default in [1, 2] {
        DynScenario::new()
            .query_rows::<Msg>("Numbers", Val::unit(), PageOptions::new(), rows(default))
            .query_rows::<Msg>("Numbers", Val::unit(), PageOptions::new().take(9), rows(3))
            .outcome(&story)
            .unwrap_or_else(|halt| panic!("{halt:?}"));
    }
    assert_eq!(runs.get(), 2);
}

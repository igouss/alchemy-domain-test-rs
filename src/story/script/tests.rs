//! The steps of a story, printed as its code.

use super::{Expects, ScriptStep, story_lines};
use crate::dynamic::Advance;
use crate::query::PageOptions;
use crate::time::Timestamp;
use std::time::Duration;

#[test]
fn each_step_prints_as_the_code_of_a_story() {
    let at = Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time");
    let steps = [
        ScriptStep::Clock(at),
        ScriptStep::FromState("Counter { value: 1 }".into()),
        ScriptStep::provide_all(&["Operator(\"sam\")".into(), "Desk(\"front\")".into()])
            .expect("two contexts"),
        ScriptStep::ProvideNamed { name: "actor".into(), value: "\"sam\"".into() },
        ScriptStep::When("Add(1)".into()),
        ScriptStep::Rejected { command: "Add(2)".into(), rejection: "TooMany".into() },
        ScriptStep::WhenAs { id: "add-4".into(), command: "Val::new(Add(4))".into() },
        ScriptStep::Rejection("Val::new(TooMany)".into()),
        ScriptStep::Replied("Count(1)".into()),
        ScriptStep::Query {
            query: "Counts".into(),
            dynamic: false,
            input: "All".into(),
            page: None,
            expects: Expects::Rows { row: "Row".into(), rows: vec![] },
        },
        ScriptStep::ClockText("soon".into()),
        ScriptStep::Advance(Advance::By(Duration::from_secs(90))),
        ScriptStep::Advance(Advance::Back(Duration::from_millis(1500))),
        ScriptStep::Advance(Advance::Invalid("a while".into())),
        ScriptStep::Holds("Positive".into()),
        ScriptStep::HoldsAsProvided("Positive".into()),
        ScriptStep::Call { operation: "Score".into(), args: "Score { total: 5 }".into() },
        ScriptStep::Answer { operation: "Score".into(), answer: Ok("Scored { risk: 9 }".into()) },
        ScriptStep::Answer { operation: "Score".into(), answer: Err("Unavailable".into()) },
        ScriptStep::Then {
            aggregate: "Counter".into(),
            target: "c-1".into(),
            events: vec!["Added(1)".into(), "Added(2)".into()],
        },
        ScriptStep::Then { aggregate: "Counter".into(), target: "c-2".into(), events: vec![] },
        ScriptStep::Died {
            command: Some("Add(3)".into()),
            defect: "overflow\nin two lines".into(),
        },
        ScriptStep::Died { command: None, defect: "a rule panics".into() },
    ];
    assert_eq!(
        story_lines(&steps, "  ").collect::<Vec<_>>(),
        [
            "  Story::new()",
            "      .clock(\"2026-01-01T00:00:00.000Z\")",
            "      // from Counter { value: 1 }, a state the rules allow",
            "      .provide((Operator(\"sam\"), Desk(\"front\")))",
            "      .provide(\"actor\", \"sam\")",
            "      .when(Add(1))",
            "      .when(Add(2))",
            "      .rejected(TooMany)",
            "      .when_as(\"add-4\", Val::new(Add(4)))",
            "      .rejected(Val::new(TooMany))",
            "      .replied(Count(1))",
            "      .query_rows(Counts, All, [] as [Row; 0])",
            "      .clock(\"soon\")",
            "      .advance(Duration::from_secs(90))",
            "      .advance(Advance::Back(Duration::from_millis(1500)))",
            "      .advance(Advance::Invalid(\"a while\"))",
            "      .holds(\"Positive\", /* the check */)",
            "      .holds_as_provided(\"Positive\", /* the check */)",
            "      .call::<Score>(Score { total: 5 })",
            "      .succeed::<Score>(Scored { risk: 9 })",
            "      .fail::<Score>(Unavailable)",
            "      .then(&Counter::at(\"c-1\"), [Added(1), Added(2)])",
            "      .then_nothing(&Counter::at(\"c-2\"))",
            "      .when(Add(3))  // dies: overflow",
            "      //   in two lines",
            "      // dies: a rule panics",
        ]
    );
    let commands: Vec<_> = steps.iter().filter_map(ScriptStep::command).collect();
    assert_eq!(commands, ["Add(1)", "Add(2)", "Val::new(Add(4))", "Add(3)"]);
}

/// A query step is named for what it expects and whether it reads a page; a dynamic story's
/// names its query and always reads a page.
#[test]
fn a_query_step_prints_as_the_query_it_asks() {
    let query = |dynamic, input: &str, page, expects| ScriptStep::Query {
        query: "Total".into(),
        dynamic,
        input: input.into(),
        page,
        expects,
    };
    let steps = [
        query(false, "All", Some(PageOptions::new().after("x").take(2)), Expects::Holds),
        query(true, "Val::new(All)", None, Expects::Answer(Some("Val::new(1)".into()))),
        query(
            true,
            "Val::new(All)",
            Some(PageOptions::new().take(1)),
            Expects::Rows { row: "Row".into(), rows: vec![None] },
        ),
        query(false, "Mine", None, Expects::Rejection),
    ];
    let written: Vec<String> = steps.iter().map(ToString::to_string).collect();
    assert_eq!(
        written,
        [
            ".query_page_is(Total, All, PageOptions::new().after(\"x\").take(2), /* a check */)",
            ".query(\"Total\", Val::new(All), PageOptions::new(), Check::equals(Val::new(1)))",
            ".query_rows::<Row>(\"Total\", Val::new(All), PageOptions::new().take(1), [/* a check */])",
            ".query_rejected(Total, Mine)",
        ]
    );
}

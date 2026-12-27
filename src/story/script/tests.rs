//! The steps of a story, printed as its code.

use super::{Expects, Probing, ScriptStep, WrittenValue, story_lines};
use crate::Timestamp;
use crate::query::PageOptions;
use std::time::Duration;

#[test]
fn each_step_prints_as_the_code_of_a_story() {
    let at = Timestamp::parse("2026-01-01T00:00:00.000Z").expect("a time");
    let steps = [
        ScriptStep::Clock(at),
        ScriptStep::Provide("(Operator(\"sam\"), Desk(\"front\"))".into()),
        ScriptStep::When("Add(1)".into()),
        ScriptStep::Rejected { command: "Add(2)".into(), rejection: "TooMany".into() },
        ScriptStep::WhenAs { id: "add-4".into(), command: "Val::new(Add(4))".into() },
        ScriptStep::Rejection("Val::new(TooMany)".into()),
        ScriptStep::Replied("Count(1)".into()),
        ScriptStep::Query {
            query: "Counts".into(),
            input: "All".into(),
            expects: Expects::Rows { page: PageOptions::new(), row: "Row".into(), rows: vec![] },
        },
        ScriptStep::ClockText("soon".into()),
        ScriptStep::Advance(Duration::from_secs(90)),
        ScriptStep::Holds { name: "Positive".into(), probing: Probing::Carried },
        ScriptStep::Holds { name: "Positive".into(), probing: Probing::AsProvided },
        ScriptStep::HoldsRule { owner: "Counter".into(), rule: "NeverNegative".into() },
        ScriptStep::Call { operation: "Score".into(), args: "Score { total: 5 }".into() },
        ScriptStep::Succeed { operation: "Score".into(), output: "Scored { risk: 9 }".into() },
        ScriptStep::Fail { operation: "Score".into(), error: "Unavailable".into() },
        ScriptStep::Given {
            aggregate: "Counter".into(),
            target: "c-1".into(),
            events: vec!["Added(1)".into()],
        },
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
            "      .provide((Operator(\"sam\"), Desk(\"front\")))",
            "      .when(Add(1))",
            "      .when(Add(2))",
            "      .rejected(TooMany)",
            "      .when_as(\"add-4\", Val::new(Add(4)))",
            "      .rejected(Val::new(TooMany))",
            "      .replied(Count(1))",
            "      .query_rows(Counts, All, PageOptions::new(), [] as [Row; 0])",
            "      .clock(\"soon\")",
            "      .advance(Duration::from_secs(90))",
            "      .holds(\"Positive\", /* the check */)",
            "      .holds_as_provided(\"Positive\", /* the check */)",
            "      .holds_rule(\"Counter\", \"NeverNegative\")",
            "      .call::<Score>(Score { total: 5 })",
            "      .succeed::<Score>(Scored { risk: 9 })",
            "      .fail::<Score>(Unavailable)",
            "      .given(&Counter::at(\"c-1\"), [Added(1)])",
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

/// A query step is named for what it expects and whether it reads a page.
#[test]
fn a_query_step_prints_as_the_query_it_asks() {
    let query = |input: &str, expects| ScriptStep::Query {
        query: "Total".into(),
        input: input.into(),
        expects,
    };
    let steps = [
        query("All", Expects::Holds { page: Some(PageOptions::new().after("x").take(2)) }),
        query("All", Expects::Answer { page: None, expected: WrittenValue::Code("1".into()) }),
        query(
            "All",
            Expects::Rows {
                page: PageOptions::new().take(1),
                row: "Row".into(),
                rows: vec![WrittenValue::Check],
            },
        ),
        query("Mine", Expects::Rejection { page: None }),
    ];
    let written: Vec<String> = steps.iter().map(ToString::to_string).collect();
    assert_eq!(
        written,
        [
            ".query_page_is(Total, All, PageOptions::new().after(\"x\").take(2), /* a check */)",
            ".query(Total, All, 1)",
            ".query_rows(Total, All, PageOptions::new().take(1), [/* a check */])",
            ".query_rejected(Total, Mine)",
        ]
    );
}

//! `Verify::driver` over small drivers of its own: what a death, a
//! panic, a session that does not start, a budget, a divergence and a
//! reference that dies do to it.

use crate::driver::HandlerDriver;
use crate::prelude::*;
use crate::spec::{Probe, Violation};
use crate::verify::{Answered, Found};

/// Adds to the total: a bump down dies, and a bump of nothing panics.
#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Bump(i64);

impl Command for Bump {
    const NAME: &'static str = "Bump";
    type Rejection = Never;
    type Reply = i64;
}

struct Total;

impl Query for Total {
    const NAME: &'static str = "Total";
    type Input = ();
    type Output = i64;
    type Rejection = Never;
}

/// A query no driver here answers.
struct Missing;

impl Query for Missing {
    const NAME: &'static str = "Missing";
    type Input = ();
    type Output = i64;
    type Rejection = Never;
}

/// A total that replies with itself after each bump, times `times`.
fn counter(times: i64) -> HandlerDriver<i64> {
    DriverBuilder::new(|| 0)
        .command::<Bump>(move |total, bump, _| {
            assert!(bump.0 != 0, "a bump of nothing");
            if bump.0 < 0 {
                return Exit::Die(Defect::new("a bump down"));
            }
            *total += bump.0;
            Exit::Success(*total * times)
        })
        .query::<Total>(|total, (), _| Exit::Success(*total))
        .build()
        .expect("one handler each")
}

/// A total that takes a bump down as any other.
fn lenient() -> HandlerDriver<i64> {
    DriverBuilder::new(|| 0)
        .command::<Bump>(|total, bump, _| {
            *total += bump.0;
            Exit::Success(*total)
        })
        .query::<Total>(|total, (), _| Exit::Success(*total))
        .build()
        .expect("one handler each")
}

#[test]
fn with_no_commands_nothing_is_verified() {
    let not = Verify::driver(&counter(1)).run().expect_err("no commands");
    assert_eq!(
        not.message,
        [
            "no commands were given: name the commands callers can send with .commands([act(...)])",
            "",
            "  ? the system never dies: unseen, looked at 0 times",
            "  0 sequences run: no length of sequence run in full, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn a_death_is_reported_with_the_shortest_sequence_to_it() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1)), act(Bump(-1))])
        .walks(0, 0)
        .run()
        .expect_err("a bump down dies");
    assert_eq!(
        not.message,
        [
            "the system never dies is broken: Bump(-1) died: a bump down",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a spec:",
            "    Spec::new()",
            "        .when(Bump(-1))",
            "",
            "  ✗ the system never dies: broken, looked at 8 times",
            "  6 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn a_panic_in_a_handler_is_a_death() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(2)), act(Bump(0))])
        .walks(0, 0)
        .run()
        .expect_err("a bump of nothing panics");
    assert_eq!(
        not.message,
        [
            "the system never dies is broken: Bump(0) panicked: a bump of nothing",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a spec:",
            "    Spec::new()",
            "        .when(Bump(0))",
            "",
            "  ✗ the system never dies: broken, looked at 4 times",
            "  6 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn a_session_that_does_not_start_stops_the_search() {
    let down = DriverBuilder::<i64>::new_async(async || Err(Defect::new("no database")))
        .command::<Bump>(|_, _, _| Exit::Success(0))
        .build()
        .expect("one handler");
    let not = Verify::driver(&down)
        .commands([act(Bump(1))])
        .run()
        .expect_err("no session");
    assert_eq!(
        not.message,
        [
            "the system could not start a session: no database",
            "",
            "  ? the system never dies: unseen, looked at 0 times",
            "  1 sequence run: no length of sequence run in full, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn a_budget_that_runs_out_leaves_the_search_undone() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1)), act(Bump(2))])
        .budget(3)
        .run()
        .expect_err("the budget ran out");
    assert_eq!(
        not.message,
        [
            "the budget of 3 sequences ran out before every sequence of 2 commands was run",
            "",
            "  ✓ the system never dies: checked, looked at 4 times",
            "  3 sequences run: every sequence of up to 1 command, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn an_invariant_whose_query_dies_is_a_death() {
    async fn missing(probe: &mut Probe<'_>) -> Result<(), Violation> {
        probe.query::<Missing>(()).await?;
        Ok(())
    }
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1))])
        .invariant("AsksWhatIsMissing", missing)
        .run()
        .expect_err("the query dies");
    assert_eq!(
        not.message,
        [
            "the system never dies is broken: AsksWhatIsMissing asked a query that died: the driver has no handler for the query Missing",
            "  The shortest sequence found that breaks it (0 commands: on a fresh session), as a spec:",
            "    Spec::new()",
            "        .holds(\"AsksWhatIsMissing\", /* the check */)",
            "",
            "  ? AsksWhatIsMissing (invariant): unseen, looked at 0 times",
            "  ✗ the system never dies: broken, looked at 202 times",
            "  202 sequences run: every sequence of up to 2 commands, and 200 walks of 12 commands (seed 1)",
        ]
        .join("\n")
    );
}

#[test]
fn a_reply_the_reference_does_not_give_is_a_divergence() {
    let reference = counter(2);
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1))])
        .walks(0, 0)
        .conforms_to(&reference)
        .run()
        .expect_err("the reference doubles");
    let breach = (not.report.properties[1].breach.as_ref()).expect("a divergence");
    assert_eq!(breach.found, Found::Searched);
    assert_eq!(
        breach.answered,
        Some(Answered {
            asked: "Bump(1)".into(),
            system: "replied 1".into(),
            reference: "replied 2".into(),
        })
    );
    breach.spec.check_on(&reference);
    let failed = breach
        .spec
        .outcome_on(&counter(1))
        .expect_err("it replies 1");
    assert_eq!(failed.reason(), "Replied: expected 2, got 1");
    assert_eq!(
        not.message,
        [
            "the system answers as its reference does is broken: they answer Bump(1) differently",
            "    the system    replied 1",
            "    the reference replied 2",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a spec, asserting what the reference answers:",
            "    Spec::new()",
            "        .when(Bump(1))",
            "        .replied(2)",
            "",
            "  ✓ the system never dies: checked, looked at 3 times",
            "  ✗ the system answers as its reference does: broken, looked at 2 times",
            "  ✓ the reference never dies: checked, looked at 2 times",
            "  2 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

#[test]
fn a_reference_that_dies_is_no_reference() {
    let reference = counter(1);
    let not = Verify::driver(&lenient())
        .commands([act(Bump(-1))])
        .walks(0, 0)
        .conforms_to(&reference)
        .probe::<Total>(())
        .run()
        .expect_err("the reference dies");
    assert_eq!(
        not.message,
        [
            "the reference never dies is broken: the reference died on Bump(-1): a bump down",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a spec:",
            "    Spec::new()",
            "        .when(Bump(-1))",
            "",
            "  ✓ the system never dies: checked, looked at 4 times",
            "  ✓ the system answers as its reference does: checked, looked at 2 times",
            "  ✗ the reference never dies: broken, looked at 4 times",
            "  2 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

/// Who is calling, as a request's middleware provides it.
#[derive(Debug)]
struct Caller(&'static str);

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Hello;

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Anonymous;

impl Command for Hello {
    const NAME: &'static str = "Hello";
    type Rejection = Anonymous;
    type Reply = String;
}

struct Who;

impl Query for Who {
    const NAME: &'static str = "Who";
    type Input = ();
    type Output = String;
    type Rejection = Anonymous;
}

/// Greets its caller by name, and says who calls; refuses one with none.
fn greeter() -> HandlerDriver<()> {
    let caller = |services: &crate::model::Services| match services.get::<Caller>() {
        Some(Caller(name)) => Exit::Success((*name).to_string()),
        None => Exit::Failure(Anonymous),
    };
    DriverBuilder::new(|| ())
        .command::<Hello>(move |(), Hello, services| caller(services))
        .query::<Who>(move |(), (), services| caller(services))
        .build()
        .expect("one handler each")
}

/// Greets sam, whoever calls.
fn sams() -> HandlerDriver<()> {
    DriverBuilder::new(|| ())
        .command::<Hello>(|(), Hello, _| Exit::Success("sam".to_string()))
        .query::<Who>(|(), (), _| Exit::Success("sam".to_string()))
        .build()
        .expect("one handler each")
}

#[test]
fn what_is_provided_reaches_every_command_query_and_check_and_starts_each_spec() {
    async fn sam_calls(probe: &mut Probe<'_>) -> Result<(), Violation> {
        let who = probe.query::<Who>(()).await?;
        (who == "sam")
            .then_some(())
            .ok_or_else(|| Violation::new(format!("{who} calls")))
    }
    let reference = sams();
    Verify::driver(&greeter())
        .commands([act(Hello)])
        .provide(Caller("sam"))
        .invariant("SamCalls", sam_calls)
        .conforms_to(&reference)
        .probe::<Who>(())
        .check();

    let not = Verify::driver(&greeter())
        .commands([act(Hello)])
        .provide(Caller("kim"))
        .walks(0, 0)
        .conforms_to(&reference)
        .run()
        .expect_err("kim is greeted");
    let breach = (not.report.properties[1].breach.as_ref()).expect("a divergence");
    assert_eq!(
        breach.spec.to_string(),
        [
            "Spec::new()",
            "    .provide(Caller(\"kim\"))",
            "    .when(Hello)",
            "    .replied(\"sam\")",
        ]
        .join("\n")
    );
    breach.spec.check_on(&reference);
    let failed = breach
        .spec
        .outcome_on(&greeter())
        .expect_err("kim is greeted");
    assert_eq!(failed.reason(), "Replied: expected \"sam\", got \"kim\"");

    // With nothing provided, the system refuses who it cannot name.
    let not = Verify::driver(&greeter())
        .commands([act(Hello)])
        .invariant("SamCalls", sam_calls)
        .walks(0, 0)
        .run()
        .expect_err("no one calls");
    let breach = (not.report.properties[0].breach.as_ref()).expect("broken");
    assert_eq!(breach.detail, "Who was rejected with Anonymous");
    assert_eq!(
        breach.spec.to_string(),
        "Spec::new()\n    .holds(\"SamCalls\", /* the check */)"
    );
}

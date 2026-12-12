//! `Verify::driver` over small drivers of its own: what a death, a
//! panic, a session that does not start, a budget, a divergence and a
//! reference that dies do to it.

use crate::driver::{App, AppDriver, Asks, Sends};
use crate::model::Services;
use crate::prelude::*;
use crate::query::PageOptions;
use crate::story::{Probe, Violation};
use crate::verify::{Answered, Found};
use alchemy_domain_derive::story;
use std::future::ready;

/// Adds to the total: a bump down dies, and a bump of nothing panics.
#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Bump(i64);

impl Command for Bump {
    const NAME: &'static str = "Bump";
    type Rejection = Never;
    type Reply = i64;
    type Context = ();
}

struct Total;

impl Query for Total {
    const NAME: &'static str = "Total";
    type Input = ();
    type Output = i64;
    type Rejection = Never;
    type Context = ();
}

/// A query no driver here answers.
struct Missing;

impl Query for Missing {
    const NAME: &'static str = "Missing";
    type Input = ();
    type Output = i64;
    type Rejection = Never;
    type Context = ();
}

/// A total that replies with itself after each bump, times the factor its
/// driver is configured with.
struct Counter {
    total: i64,
    times: i64,
}

impl App for Counter {
    type Config = i64;
    type Commands = (Bump,);
    type Queries = (Total,);

    fn start(times: &i64) -> impl Future<Output = Result<Counter, Defect>> {
        ready(Ok(Counter { total: 0, times: *times }))
    }
}

impl Sends<Bump> for Counter {
    fn send(&mut self, bump: Bump, _: &Services) -> impl Future<Output = Exit<i64, Never>> {
        assert!(bump.0 != 0, "a bump of nothing");
        ready(if bump.0 < 0 {
            Exit::Die(Defect::new("a bump down"))
        } else {
            self.total += bump.0;
            Exit::Success(self.total * self.times)
        })
    }
}

impl Asks<Total> for Counter {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<i64, Never>> {
        ready(Exit::Success(self.total))
    }
}

/// The counter, replying with its total times `times`.
fn counter(times: i64) -> AppDriver<Counter> {
    AppDriver::new(times)
}

/// A total that takes a bump down as any other.
struct Lenient(i64);

impl App for Lenient {
    type Config = ();
    type Commands = (Bump,);
    type Queries = (Total,);

    fn start((): &()) -> impl Future<Output = Result<Lenient, Defect>> {
        ready(Ok(Lenient(0)))
    }
}

impl Sends<Bump> for Lenient {
    fn send(&mut self, bump: Bump, _: &Services) -> impl Future<Output = Exit<i64, Never>> {
        self.0 += bump.0;
        ready(Exit::Success(self.0))
    }
}

impl Asks<Total> for Lenient {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<i64, Never>> {
        ready(Exit::Success(self.0))
    }
}

/// A total whose store cannot be reached.
struct Down;

impl App for Down {
    type Config = ();
    type Commands = (Bump,);
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<Down, Defect>> {
        ready(Err(Defect::new("no database")))
    }
}

impl Sends<Bump> for Down {
    fn send(&mut self, _: Bump, _: &Services) -> impl Future<Output = Exit<i64, Never>> {
        ready(Exit::Success(0))
    }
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
#[story]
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
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a story:",
            "    Story::new()",
            "        .when(Bump(-1))",
            "",
            "  ✗ the system never dies: broken, looked at 8 times",
            "  6 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
    );
}

#[test]
#[story]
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
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a story:",
            "    Story::new()",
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
    let not = Verify::driver(&AppDriver::<Down>::default())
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
#[story]
fn an_invariant_whose_query_dies_is_a_death() {
    async fn missing(probe: &mut Probe<'_>) -> Result<(), Violation> {
        probe.query(Missing, ()).await?;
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
            "the system never dies is broken: AsksWhatIsMissing asked a query that died: the app does not list the query Missing in its Queries",
            "  The shortest sequence found that breaks it (0 commands: on a fresh session), as a story:",
            "    Story::new()",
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
#[story]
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
        Some(Answered { asked: "Bump(1)", system: "replied 1", reference: "replied 2" })
    );
    breach.story.check_on(&reference);
    let failed = breach.story.outcome_on(&counter(1)).expect_err("it replies 1");
    assert_eq!(failed.reason(), "Replied: expected 2, got 1");
    assert_eq!(
        not.message,
        [
            "the system answers as its reference does is broken: they answer Bump(1) differently",
            "    the system    replied 1",
            "    the reference replied 2",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a story, asserting what the reference answers:",
            "    Story::new()",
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
#[story]
fn a_reference_that_dies_is_no_reference() {
    let reference = counter(1);
    let not = Verify::driver(&AppDriver::<Lenient>::default())
        .commands([act(Bump(-1))])
        .walks(0, 0)
        .conforms_to(&reference)
        .probe(Total, ())
        .run()
        .expect_err("the reference dies");
    assert_eq!(
        not.message,
        [
            "the reference never dies is broken: the reference died on Bump(-1): a bump down",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a story:",
            "    Story::new()",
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
    type Context = ();
}

struct Who;

impl Query for Who {
    const NAME: &'static str = "Who";
    type Input = ();
    type Output = String;
    type Rejection = Anonymous;
    type Context = ();
}

/// Greets its caller by name, and says who calls; refuses one with none.
struct Greeter;

/// Who calls, by name.
fn caller(services: &Services) -> Exit<String, Anonymous> {
    match services.get::<Caller>() {
        Some(Caller(name)) => Exit::Success((*name).to_string()),
        None => Exit::Failure(Anonymous),
    }
}

impl App for Greeter {
    type Config = ();
    type Commands = (Hello,);
    type Queries = (Who,);

    fn start((): &()) -> impl Future<Output = Result<Greeter, Defect>> {
        ready(Ok(Greeter))
    }
}

impl Sends<Hello> for Greeter {
    fn send(
        &mut self,
        Hello: Hello,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Anonymous>> {
        ready(caller(services))
    }
}

impl Asks<Who> for Greeter {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Anonymous>> {
        ready(caller(services))
    }
}

fn greeter() -> AppDriver<Greeter> {
    AppDriver::default()
}

/// Greets sam, whoever calls.
struct Sams;

impl App for Sams {
    type Config = ();
    type Commands = (Hello,);
    type Queries = (Who,);

    fn start((): &()) -> impl Future<Output = Result<Sams, Defect>> {
        ready(Ok(Sams))
    }
}

impl Sends<Hello> for Sams {
    fn send(
        &mut self,
        Hello: Hello,
        _: &Services,
    ) -> impl Future<Output = Exit<String, Anonymous>> {
        ready(Exit::Success("sam".to_string()))
    }
}

impl Asks<Who> for Sams {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<String, Anonymous>> {
        ready(Exit::Success("sam".to_string()))
    }
}

fn sams() -> AppDriver<Sams> {
    AppDriver::default()
}

#[test]
#[story]
fn what_is_provided_reaches_every_command_query_and_check_and_starts_each_story() {
    async fn sam_calls(probe: &mut Probe<'_>) -> Result<(), Violation> {
        let who = probe.query(Who, ()).await?;
        (who == "sam").then_some(()).ok_or_else(|| Violation::new(format!("{who} calls")))
    }
    let reference = sams();
    Verify::driver(&greeter())
        .commands([act(Hello)])
        .provide(Caller("sam"))
        .invariant("SamCalls", sam_calls)
        .conforms_to(&reference)
        .probe(Who, ())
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
        breach.story.to_string(),
        [
            "Story::new()",
            "    .provide(Caller(\"kim\"))",
            "    .when(Hello)",
            "    .replied(\"sam\")",
        ]
        .join("\n")
    );
    breach.story.check_on(&reference);
    let failed = breach.story.outcome_on(&greeter()).expect_err("kim is greeted");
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
    assert_eq!(breach.story.to_string(), "Story::new()\n    .holds(\"SamCalls\", /* the check */)");
}

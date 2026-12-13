//! `Verify::driver` over small drivers of its own: what a death, a
//! panic, a session that does not start, a budget, a divergence and a
//! reference that dies do to it.

use crate::driver::{App, AppDriver, Asks, Sends};
use crate::model::Services;
use crate::prelude::*;
use crate::query::PageOptions;
use crate::snapshot::assert_snapshot;
use crate::story::{AsProvided, Probe, Violation};
use crate::verify::{Answered, Found};
use alchemy_domain_derive::story;
use std::cell::Cell;
use std::convert::Infallible;
use std::future::ready;
use std::rc::Rc;

/// Adds to the total: a bump down dies, and a bump of nothing panics.
#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(reply = i64)]
struct Bump(i64);

#[derive(alchemy_domain_derive::Query)]
#[query(output = i64)]
struct Total;

/// A query no driver here answers.
#[derive(alchemy_domain_derive::Query)]
#[query(output = i64)]
struct Missing;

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
    fn send(&mut self, bump: Bump, _: &Services) -> impl Future<Output = Exit<i64, Infallible>> {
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
    ) -> impl Future<Output = Exit<i64, Infallible>> {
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
    fn send(&mut self, bump: Bump, _: &Services) -> impl Future<Output = Exit<i64, Infallible>> {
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
    ) -> impl Future<Output = Exit<i64, Infallible>> {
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
    fn send(&mut self, _: Bump, _: &Services) -> impl Future<Output = Exit<i64, Infallible>> {
        ready(Exit::Success(0))
    }
}

#[test]
fn with_no_commands_nothing_is_verified() {
    let not = Verify::driver(&counter(1)).run().expect_err("no commands");
    assert_snapshot!("with_no_commands_nothing_is_verified", not.message());
}

#[test]
#[story]
fn a_death_is_reported_with_the_shortest_sequence_to_it() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1)), act(Bump(-1))])
        .walks(0, 0)
        .run()
        .expect_err("a bump down dies");
    assert_snapshot!("a_death_is_reported_with_the_shortest_sequence_to_it", not.message());
}

#[test]
#[story]
fn a_panic_in_a_handler_is_a_death() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(2)), act(Bump(0))])
        .walks(0, 0)
        .run()
        .expect_err("a bump of nothing panics");
    assert_snapshot!("a_panic_in_a_handler_is_a_death", not.message());
}

#[test]
fn a_session_that_does_not_start_stops_the_search() {
    let not = Verify::driver(&AppDriver::<Down>::default())
        .commands([act(Bump(1))])
        .run()
        .expect_err("no session");
    assert_snapshot!("a_session_that_does_not_start_stops_the_search", not.message());
}

#[test]
fn a_budget_that_runs_out_leaves_the_search_undone() {
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1)), act(Bump(2))])
        .budget(3)
        .run()
        .expect_err("the budget ran out");
    assert_snapshot!("a_budget_that_runs_out_leaves_the_search_undone", not.message());
}

#[test]
#[story]
fn an_invariant_whose_query_dies_is_a_death() {
    async fn missing(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
        probe.query(Missing, ()).await?;
        Ok(())
    }
    let not = Verify::driver(&counter(1))
        .commands([act(Bump(1))])
        .invariant("AsksWhatIsMissing", missing)
        .run()
        .expect_err("the query dies");
    assert_snapshot!("missing", not.message());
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
    let breach = (not.report().rules()[1].breach()).expect("a divergence");
    assert_eq!(breach.found(), Found::Searched);
    assert_eq!(
        breach.answered(),
        Some(&Answered { asked: "Bump(1)", system: "replied 1", reference: "replied 2" })
    );
    breach.story().expect("a driver's breach is a story").check_on(&reference);
    let failed = breach
        .story()
        .expect("a driver's breach is a story")
        .outcome_on(&counter(1))
        .expect_err("it replies 1");
    assert_eq!(failed.reason(), "Replied: expected 2, got 1");
    assert_snapshot!("a_reply_the_reference_does_not_give_is_a_divergence", not.message());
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
    assert_snapshot!("a_reference_that_dies_is_no_reference", not.message());
}

/// Who is calling, as a request's middleware provides it.
#[derive(Clone, Debug)]
struct Caller(&'static str);

impl RequestContext for Caller {}

#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(rejection = Anonymous, reply = String)]
struct Hello;

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Anonymous;

#[derive(alchemy_domain_derive::Query)]
#[query(output = String, rejection = Anonymous)]
struct Who;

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
    async fn sam_calls(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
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
    let breach = (not.report().rules()[1].breach()).expect("a divergence");
    assert_snapshot!(
        "sam_calls",
        breach.story().expect("a driver's breach is a story").to_string()
    );
    breach.story().expect("a driver's breach is a story").check_on(&reference);
    let failed = breach
        .story()
        .expect("a driver's breach is a story")
        .outcome_on(&greeter())
        .expect_err("kim is greeted");
    assert_eq!(failed.reason(), "Replied: expected \"sam\", got \"kim\"");
    let pasted = Story::new().provide(Caller("kim")).when(Hello).replied("sam".to_string());
    assert_eq!(
        pasted.to_string(),
        breach.story().expect("a driver's breach is a story").to_string()
    );
    pasted.check_on(&reference);
    let failed = pasted.outcome_on(&greeter()).expect_err("kim is greeted");
    assert_eq!(failed.reason(), "Replied: expected \"sam\", got \"kim\"");

    // With nothing provided, the system refuses who it cannot name.
    let not = Verify::driver(&greeter())
        .commands([act(Hello)])
        .invariant("SamCalls", sam_calls)
        .walks(0, 0)
        .run()
        .expect_err("no one calls");
    let breach = (not.report().rules()[0].breach()).expect("broken");
    assert_eq!(breach.detail(), "Who was rejected with Anonymous");
    let pasted = Story::new().holds_as_provided("SamCalls", sam_calls);
    assert_eq!(
        breach.story().expect("a driver's breach is a story").to_string(),
        pasted.to_string()
    );

    // Given kim, the invariant breaks on a fresh session, and the story it
    // prints, its check pasted in, asks as kim: it fails, and holds as sam.
    let not = Verify::driver(&greeter())
        .commands([act(Hello)])
        .provide(Caller("kim"))
        .invariant("SamCalls", sam_calls)
        .walks(0, 0)
        .run()
        .expect_err("kim calls");
    let breach = (not.report().rules()[0].breach()).expect("broken");
    let pasted = Story::new().provide(Caller("kim")).holds_as_provided("SamCalls", sam_calls);
    assert_eq!(
        breach.story().expect("a driver's breach is a story").to_string(),
        pasted.to_string()
    );
    let failed = pasted.outcome_on(&greeter()).expect_err("kim calls");
    assert_eq!(failed.reason(), "Holds: SamCalls does not hold: kim calls");
    let as_sam = Story::new().provide(Caller("sam")).holds_as_provided("SamCalls", sam_calls);
    as_sam.check_on(&greeter());
}

/// Replies with its bump times the factor its driver holds, and dies on a
/// second bump, counting on the tally its driver holds each bump after that.
struct Once {
    bumps: u32,
    times: i64,
    after_death: Rc<Cell<u32>>,
}

impl App for Once {
    type Config = (i64, Rc<Cell<u32>>);
    type Commands = (Bump,);
    type Queries = ();

    fn start(
        (times, after_death): &(i64, Rc<Cell<u32>>),
    ) -> impl Future<Output = Result<Once, Defect>> {
        ready(Ok(Once { bumps: 0, times: *times, after_death: after_death.clone() }))
    }
}

impl Sends<Bump> for Once {
    fn send(&mut self, bump: Bump, _: &Services) -> impl Future<Output = Exit<i64, Infallible>> {
        self.bumps += 1;
        ready(match self.bumps {
            1 => Exit::Success(bump.0 * self.times),
            2 => Exit::Die(Defect::new("a second bump")),
            _ => {
                self.after_death.set(self.after_death.get() + 1);
                Exit::Success(0)
            }
        })
    }
}

#[test]
#[story]
fn a_sequence_ends_at_a_death_and_after_a_divergence_goes_on_against_the_system_alone() {
    let (system_after, reference_after) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let reference = AppDriver::<Once>::new((2, reference_after.clone()));
    let not = Verify::driver(&AppDriver::<Once>::new((1, system_after.clone())))
        .commands([act(Bump(1))])
        .depth(3)
        .walks(0, 0)
        .conforms_to(&reference)
        .run()
        .expect_err("it diverges, then dies");
    let died = (not.report().rules()[0].breach()).expect("a second bump dies");
    assert_eq!((died.commands(), died.detail()), (2, "Bump(1) died: a second bump"));
    let diverged = (not.report().rules()[1].breach()).expect("the reference doubles");
    assert_eq!(diverged.commands(), 1);
    assert!(not.report().rules()[2].breach().is_none(), "the reference was sent a second bump");
    assert_eq!((system_after.get(), reference_after.get()), (0, 0));
}

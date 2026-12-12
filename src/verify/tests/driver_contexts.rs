//! `Verify::driver` over an app whose command declares a request context:
//! each act is sent with each value given of it, and one given none fails
//! the verification, as a model's does.

use crate::driver::{App, AppDriver, Asks, Driver, DriverFuture, Sends};
use crate::dynamic::{Key, Val};
use crate::model::Services;
use crate::prelude::*;
use crate::query::PageOptions;
use crate::snapshot::assert_snapshot;
use crate::story::{Probe, Violation};
use alchemy_domain_derive::story;
use std::future::ready;

/// Who waves, as a request's middleware provides it.
#[derive(Clone, Debug)]
struct Waver(&'static str);

impl RequestContext for Waver {}

#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(context = Waver, reply = String)]
struct Wave;

/// Replies with who waves, and dies when kim does.
struct Waves;

impl App for Waves {
    type Config = ();
    type Commands = (Wave,);
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<Waves, Defect>> {
        ready(Ok(Waves))
    }
}

impl Sends<Wave> for Waves {
    fn send(
        &mut self,
        Wave: Wave,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Never>> {
        ready(match services.get::<Waver>() {
            Some(Waver("kim")) => Exit::Die(Defect::new("kim may not wave")),
            Some(Waver(name)) => Exit::Success((*name).to_string()),
            None => Exit::Die(Defect::new("no one waves")),
        })
    }
}

#[test]
#[story]
fn each_act_is_sent_with_each_value_given_of_the_context_its_command_declares() {
    let not = Verify::driver(&AppDriver::<Waves>::default())
        .provide(Waver("sam"))
        .provide(Waver("kim"))
        .commands([act(Wave)])
        .walks(0, 0)
        .run()
        .expect_err("kim waves");
    assert_snapshot!(
        "each_act_is_sent_with_each_value_given_of_the_context_its_command_declares",
        not.message
    );
    let breach = (not.report.properties[0].breach.as_ref()).expect("broken");
    let failed = breach.story.outcome_on(&AppDriver::<Waves>::default()).expect_err("kim waves");
    assert_eq!(failed.reason(), "When: Wave died: kim may not wave");
}

#[test]
#[story]
fn a_command_whose_context_is_given_no_value_fails_the_verification() {
    let not = Verify::driver(&AppDriver::<Waves>::default())
        .commands([act(Wave)])
        .run()
        .expect_err("no one waves");
    assert_snapshot!(
        "a_command_whose_context_is_given_no_value_fails_the_verification",
        not.message
    );
}

/// Which hand waves: a second request context.
#[derive(Clone, Debug)]
struct Hand(&'static str);

impl RequestContext for Hand {}

#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(context = (Waver, Hand), reply = String)]
struct WaveHand;

/// Replies with who waves which hand, and dies when a left hand does.
struct BothHands;

impl App for BothHands {
    type Config = ();
    type Commands = (WaveHand,);
    type Queries = ();

    fn start((): &()) -> impl Future<Output = Result<BothHands, Defect>> {
        ready(Ok(BothHands))
    }
}

impl Sends<WaveHand> for BothHands {
    fn send(
        &mut self,
        WaveHand: WaveHand,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Never>> {
        ready(match (services.get::<Waver>(), services.get::<Hand>()) {
            (Some(_), Some(Hand("left"))) => Exit::Die(Defect::new("the left hand may not wave")),
            (Some(Waver(name)), Some(Hand(hand))) => Exit::Success(format!("{name}: {hand}")),
            _ => Exit::Die(Defect::new("no one waves")),
        })
    }
}

/// The story a verification prints provides a command that declares two
/// request contexts both as one value, their tuple, before it.
#[test]
#[story]
fn an_act_whose_command_declares_two_contexts_is_provided_both_as_one_value() {
    let not = Verify::driver(&AppDriver::<BothHands>::default())
        .provide(Waver("sam"))
        .provide(Hand("right"))
        .provide(Hand("left"))
        .commands([act(WaveHand)])
        .walks(0, 0)
        .run()
        .expect_err("the left hand waves");
    assert_snapshot!(
        "an_act_whose_command_declares_two_contexts_is_provided_both_as_one_value",
        not.message
    );
    let breach = (not.report.properties[0].breach.as_ref()).expect("broken");
    let failed = breach.story.outcome_on(&AppDriver::<BothHands>::default()).expect_err("left");
    assert_eq!(failed.reason(), "When: WaveHand died: the left hand may not wave");
}

/// Who watches, which no command declares.
#[derive(Debug)]
enum Watcher {
    Sam,
    Kim,
}

#[test]
#[story]
fn a_service_no_command_declares_given_more_than_once_fails_the_verification() {
    let not = Verify::driver(&AppDriver::<Waves>::default())
        .provide(Waver("sam"))
        .provide(Watcher::Sam)
        .provide(Watcher::Kim)
        .commands([act(Wave)])
        .run()
        .expect_err("which watcher");
    assert_snapshot!(
        "a_service_no_command_declares_given_more_than_once_fails_the_verification",
        not.message
    );
}

/// Who waves, as the system answers it.
#[derive(alchemy_domain_derive::Query)]
#[query(output = String)]
struct Waving;

/// Calls out, declaring no context.
#[derive(
    Clone, Debug, PartialEq, alchemy_domain_derive::Message, alchemy_domain_derive::Command,
)]
#[command(reply = String)]
struct Call;

/// Who waves, by the value of `Waver` it is sent with.
fn waver(services: &Services) -> String {
    services.get::<Waver>().map_or_else(|| "no one".to_string(), |Waver(name)| (*name).to_string())
}

/// Sam waves, as the system answers it.
async fn sam_waves(probe: &mut Probe<'_>) -> Result<(), Violation> {
    let who = probe.query(Waving, ()).await?;
    (who == "sam").then_some(()).ok_or_else(|| Violation::new(format!("{who} waves")))
}

/// Replies with who waves and answers who does; a call dies when kim does.
struct Hands;

impl App for Hands {
    type Config = ();
    type Commands = (Wave, Call);
    type Queries = (Waving,);

    fn start((): &()) -> impl Future<Output = Result<Hands, Defect>> {
        ready(Ok(Hands))
    }
}

impl Sends<Wave> for Hands {
    fn send(
        &mut self,
        Wave: Wave,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Never>> {
        ready(Exit::Success(waver(services)))
    }
}

impl Sends<Call> for Hands {
    fn send(
        &mut self,
        Call: Call,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Never>> {
        ready(match waver(services).as_str() {
            "kim" => Exit::Die(Defect::new("kim calls")),
            name => Exit::Success(name.to_string()),
        })
    }
}

impl Asks<Waving> for Hands {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        services: &Services,
    ) -> impl Future<Output = Exit<String, Never>> {
        ready(Exit::Success(waver(services)))
    }
}

#[test]
#[story]
fn queries_and_commands_that_declare_none_are_sent_with_the_value_provided_last_the_first_to_begin_with()
 {
    let not = Verify::driver(&AppDriver::<Hands>::default())
        .provide(Waver("sam"))
        .provide(Waver("kim"))
        .commands([act(Wave), act(Call)])
        .invariant("SamWaves", sam_waves)
        .depth(2)
        .walks(0, 0)
        .run()
        .expect_err("kim waves, then calls");
    let waves = (not.report.properties[0].breach.as_ref()).expect("kim waves");
    assert_eq!((waves.commands, waves.detail.as_str()), (1, "kim waves"));
    let calls = (not.report.properties[1].breach.as_ref()).expect("kim calls");
    assert_eq!((calls.commands, calls.detail.as_str()), (2, "Call died: kim calls"));
}

/// Waves for whoever it is sent with, written by hand against the erased
/// trait: it knows no command's types, and dies when kim waves.
struct ByHand;

impl Driver for ByHand {
    type Session = ();

    fn start(&self) -> DriverFuture<'_, Result<(), Defect>> {
        Box::pin(ready(Ok(())))
    }

    fn send<'a>(
        &'a self,
        (): &'a mut (),
        _: &'a Key,
        _: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(ready(match waver(services).as_str() {
            "kim" => Exit::Die(Defect::new("kim may not wave")),
            name => Exit::Success(Val::new(name.to_string())),
        }))
    }

    fn query<'a>(
        &'a self,
        (): &'a mut (),
        _: &'a Key,
        _: &'a Val,
        _: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(ready(Exit::Success(Val::new(waver(services)))))
    }
}

#[test]
#[story]
fn a_driver_that_knows_no_command_sends_everything_with_the_last_value_given_of_each_type() {
    let not = Verify::driver(&ByHand)
        .provide(Waver("sam"))
        .provide(Waver("kim"))
        .commands([act(Wave)])
        .invariant("SamWaves", sam_waves)
        .walks(0, 0)
        .run()
        .expect_err("kim waves");
    let waves = (not.report.properties[0].breach.as_ref()).expect("kim waves");
    assert_eq!((waves.commands, waves.detail.as_str()), (0, "kim waves"));
    let dies = (not.report.properties[1].breach.as_ref()).expect("kim may not wave");
    assert_eq!((dies.commands, dies.detail.as_str()), (1, "Wave died: kim may not wave"));
}

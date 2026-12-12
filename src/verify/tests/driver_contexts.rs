//! `Verify::driver` over an app whose command declares a request context:
//! each act is sent with each value given of it, and one given none fails
//! the verification, as a model's does.

use crate::driver::{App, AppDriver, Sends};
use crate::model::Services;
use crate::prelude::*;
use alchemy_domain_derive::story;
use std::future::ready;

/// Who waves, as a request's middleware provides it.
#[derive(Debug)]
struct Waver(&'static str);

impl RequestContext for Waver {}

#[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
struct Wave;

impl Command for Wave {
    const NAME: &'static str = "Wave";
    type Rejection = Never;
    type Reply = String;
    type Context = Waver;
}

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
    assert_eq!(
        not.message,
        [
            "the system never dies is broken: Wave died: kim may not wave",
            "  The shortest sequence found that breaks it (1 command: every shorter sequence was run), as a story:",
            "    Story::new()",
            "        .provide(Waver(\"sam\"))",
            "        .provide(Waver(\"kim\"))",
            "        .when(Wave)",
            "",
            "  ✗ the system never dies: broken, looked at 8 times",
            "  6 sequences run: every sequence of up to 2 commands, and no walks",
        ]
        .join("\n")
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
    assert_eq!(
        not.message,
        [
            "Wave needs the request context Waver: give Verify a value of it with .provide(..)",
            "",
            "  ? the system never dies: unseen, looked at 0 times",
            "  0 sequences run: no length of sequence run in full, and no walks",
        ]
        .join("\n")
    );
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
    assert_eq!(
        not.message,
        [
            "Verify provides Watcher more than once, and no command given declares it as its request context",
            "",
            "  ? the system never dies: unseen, looked at 0 times",
            "  0 sequences run: no length of sequence run in full, and no walks",
        ]
        .join("\n")
    );
}

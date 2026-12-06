//! What a rewrite hands a projection, as upstream's in-memory platform takes
//! a rewrite's revisions into a key's input log (InMemory.ts `reviseIntake`,
//! Kernel.ts `projectionRewrites`; a probe of upstream's runner gave the same):
//! an event a key was given and that changed is a new row of its log, one
//! input per route it had or has, sharing the row's position; an event newly
//! given to a key is an ordinary input there, for `project`.

use super::{forget_sam, opened};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, Rewrites, Rewritten, StreamWrites};
use bank_domain::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// What each key of `Holders` was handed, in order.
#[derive(Default)]
struct Handed(RefCell<BTreeMap<String, Vec<String>>>);

impl Handed {
    fn push(&self, key: &str, line: String) {
        (self.0.borrow_mut().entry(key.to_string()).or_default()).push(line);
    }

    fn of(&self, key: &str) -> Vec<String> {
        self.0.borrow().get(key).cloned().unwrap_or_default()
    }
}

/// An account's opening, to the account (route `account`) and to its holder
/// (route `holder`): one key when the holder is the account's id.
struct Holders {
    handed: Rc<Handed>,
}

impl Projection for Holders {
    const NAME: &'static str = "Holders";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().rewrites::<Account>();
    }
}

impl Projects<Account> for Holders {
    fn consumes(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::AccountOpened { .. })
    }

    fn keys(source: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
        match event {
            AccountEvent::AccountOpened { owner, .. } => vec![
                To::route("account", source.id()),
                To::route("holder", owner.to_string()),
            ],
            _ => Vec::new(),
        }
    }

    fn project(&self, input: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let route = input.route.unwrap_or_default();
        (self.handed).push(input.key, format!("project {route} @{}", input.position));
        Ok(())
    }
}

impl Rewrites<Account> for Holders {
    fn rewrite(&self, input: &Rewritten<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let route = input.route.unwrap_or_default();
        let was = if input.before.is_some() { "had" } else { "-" };
        let is = if input.after.is_some() { "has" } else { "-" };
        (self.handed).push(
            input.key,
            format!("rewrite {route} @{} {was}/{is}", input.position),
        );
        Ok(())
    }
}

fn story() -> Story {
    let model = Model::builder("Accounts")
        .aggregate::<Account>()
        .projection_with(|resources| Holders {
            handed: resources.shared(),
        })
        .rewrite::<ForgetOwner>()
        .build()
        .expect("a model");
    Story::new(model)
}

#[test]
fn a_changed_input_is_a_new_row_of_its_key_whose_routes_share_its_position() {
    let sam = Account::at("sam");
    story()
        .scenario()
        .given(&sam, [opened("sam")])
        .rewrite(&sam, forget_sam())
        .resource::<Handed>(|handed| {
            handed.of("sam")
                == [
                    "project account @1",
                    "project holder @1",
                    "rewrite account @2 had/has",
                    "rewrite holder @2 had/-",
                ]
        })
        .check();
}

#[test]
fn an_event_newly_given_to_a_key_is_an_ordinary_input_there() {
    let sam = Account::at("sam");
    story()
        .scenario()
        .given(&sam, [opened("sam")])
        .rewrite(&sam, forget_sam())
        .resource::<Handed>(|handed| handed.of("") == ["project holder @1"])
        .check();
}

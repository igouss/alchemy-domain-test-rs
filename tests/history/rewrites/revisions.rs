//! What a rewrite hands a projection, as upstream's in-memory platform does: a changed input is
//! a new row whose routes share its position; an event newly given to a key is a plain input. A
//! view, which a rewrite folds again from the start, numbers its folds again.

use super::forget_sam;
use crate::opened::opened_by;
use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects, Rewrites, Rewritten};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Defect, Fold, Folds, InMemory, Model, Story, View, story, variants,
};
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
#[derive(Projection)]
#[projection(sources(Account), rewrites(Account))]
struct Holders {
    handed: Rc<Handed>,
}

impl Projects<Account> for Holders {
    const ON: Variants<AccountEvent> = variants![AccountEvent::AccountOpened];

    fn keys(source: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
        match event {
            AccountEvent::AccountOpened { owner, .. } => {
                vec![To::route("account", source.id()), To::route("holder", owner.clone())]
            }
            _ => Vec::new(),
        }
    }

    fn project(&mut self, input: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let route = input.route.unwrap_or_default();
        (self.handed).push(input.key, format!("project {route} @{}", input.position));
        Ok(())
    }
}

impl Rewrites<Account> for Holders {
    fn rewrite(
        &mut self,
        input: &Rewritten<'_, Account>,
        _: &mut StreamWrites,
    ) -> Result<(), Defect> {
        let route = input.route.unwrap_or_default();
        let was = if input.change.before().is_some() { "had" } else { "-" };
        let is = if input.change.after().is_some() { "has" } else { "-" };
        (self.handed).push(input.key, format!("rewrite {route} @{} {was}/{is}", input.position));
        Ok(())
    }
}

fn in_memory() -> InMemory {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .projection(|resources| Holders { handed: resources.shared() })
        .rewrite::<ForgetOwner>()
        .build()
        .expect("a model");
    InMemory::new(model)
}

#[test]
#[story]
fn a_changed_input_is_a_new_row_of_its_key_whose_routes_share_its_position() {
    let sam = Account::at("sam");
    Story::new()
        .given(&sam, [opened_by("sam")])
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
        .check_on(&in_memory());
}

#[test]
#[story]
fn an_event_newly_given_to_a_key_is_an_ordinary_input_there() {
    let sam = Account::at("sam");
    Story::new()
        .given(&sam, [opened_by("sam")])
        .rewrite(&sam, forget_sam())
        .resource::<Handed>(|handed| handed.of("") == ["project holder @1"])
        .check_on(&in_memory());
}

/// Each fold of an account's events, by route, with its position: its opening goes to the account
/// (route `account`) and to its holder (route `holder`), its other events to the account.
#[derive(Debug, View)]
#[view(state = Vec<String>, sources(Account))]
struct Folded;

impl Folds<Account> for Folded {
    fn keys(source: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
        match event {
            AccountEvent::AccountOpened { owner, .. } => {
                vec![To::route("account", source.id()), To::route("holder", owner.clone())]
            }
            _ => vec![To::key(source.id())],
        }
    }

    fn fold(mut folded: Vec<String>, fold: &Fold<'_, Account>) -> Vec<String> {
        folded.push(format!("{} @{}", fold.route.unwrap_or("-"), fold.position));
        folded
    }
}

#[test]
#[story]
fn a_view_key_numbers_its_folds_and_a_rewrite_numbers_them_again() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .view(Folded)
        .rewrite::<ForgetOwner>()
        .build()
        .expect("a model");
    let sam = Account::at("sam");
    let folds = |folds: &[&str]| folds.iter().map(ToString::to_string).collect::<Vec<_>>();
    Story::new()
        .given(
            &sam,
            [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }],
        )
        .view(Folded, "sam", folds(&["account @1", "holder @1", "- @2"]))
        .rewrite(&sam, forget_sam())
        .view(Folded, "sam", folds(&["account @1", "- @2"]))
        .view(Folded, "", folds(&["holder @1"]))
        .check_on(&InMemory::new(model));
}

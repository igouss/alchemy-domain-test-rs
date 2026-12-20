//! What a rewrite's `event` is handed: the variants it `CHANGES`, every one
//! unless it says otherwise; it keeps the others.

use crate::opened::opened_by;
use crate::snapshot::assert_snapshot;
use alchemy_domain_test::message::Variants;
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::rewrite::Rewrite;
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{
    Aggregate, Block, Defect, Envelope, Fold, InMemory, Message, Model, Story, story, variants,
};
use bank_domain::*;

/// What both rewrites below do to an event they are handed: forget the
/// owner, and remove a deposit.
fn forget_owner_and_deposits(event: &AccountEvent) -> Option<AccountEvent> {
    match event {
        AccountEvent::AccountOpened { customer_id, tax_id, .. } => {
            let (customer_id, tax_id) = (customer_id.clone(), tax_id.clone());
            Some(AccountEvent::AccountOpened { customer_id, owner: String::new(), tax_id })
        }
        AccountEvent::MoneyDeposited { .. } => None,
        other => Some(other.clone()),
    }
}

/// Handed deposits only, so it keeps the owner.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DropDeposits;

impl Rewrite for DropDeposits {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        forget_owner_and_deposits(event)
    }
}

/// Handed every variant, as it names none.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct ForgetOwnerAndDeposits;

impl Rewrite for ForgetOwnerAndDeposits {
    type Aggregate = Account;
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        forget_owner_and_deposits(event)
    }
}

#[test]
#[story]
fn a_rewrite_hands_its_event_only_the_variants_it_changes_and_every_one_by_default() {
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .rewrite::<DropDeposits>()
        .rewrite::<ForgetOwnerAndDeposits>()
        .build()
        .expect("a model");
    let sam = Account::at("sam-1");
    let history =
        [opened_by("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }];
    let emptied_of = |owner: &'static str| {
        move |account: &AccountState| {
            account.as_open().is_some_and(|open| open.owner == owner && open.balance == 0)
        }
    };
    Story::new()
        .given(&sam, history.clone())
        .rewrite(&sam, DropDeposits)
        .state_is(&sam, emptied_of("sam"))
        .check_on(&InMemory::new(model.clone()));
    Story::new()
        .given(&sam, history)
        .rewrite(&sam, ForgetOwnerAndDeposits)
        .state_is(&sam, emptied_of(""))
        .check_on(&InMemory::new(model));
}

/// Removes an account, though it names deposits as all it changes.
#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DeleteDepositor;

impl Rewrite for DeleteDepositor {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited];
    const DELETES: bool = true;
}

/// Every freeze, with no rewrite handler.
#[derive(Projection)]
#[projection(sources(Account))]
struct Freezes;

impl Projects<Account> for Freezes {
    const ON: Variants<AccountEvent> = variants![AccountEvent::AccountFrozen];

    fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

#[test]
#[story]
fn a_delete_reaches_a_projection_of_a_variant_its_changes_do_not_name() {
    let sam = Account::at("sam-1");
    let kept = Model::builder("Accounts")
        .aggregate(Account)
        .projection(|_| Freezes)
        .rewrite::<DropDeposits>()
        .build()
        .expect("a model");
    Story::new()
        .given(&sam, [opened_by("sam")])
        .rewrite(&sam, DropDeposits)
        .check_on(&InMemory::new(kept));
    let deleted = Model::builder("Accounts")
        .aggregate(Account)
        .projection(|_| Freezes)
        .rewrite::<DeleteDepositor>()
        .build()
        .expect("a model");
    let failed = Story::new()
        .given(&sam, [opened_by("sam")])
        .outcome_on(&InMemory::new(deleted))
        .expect_err("the projection cannot follow the delete");
    assert_eq!(failed.step(), None);
    assert_snapshot!(
        "a_delete_reaches_a_projection_of_a_variant_its_changes_do_not_name",
        failed.reason()
    );
}

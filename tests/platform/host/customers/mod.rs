//! Rewrite.test.ts's model: customers and their accounts, the views and projections built from
//! them, and their rewrites and compactions.

mod account;
mod customer;
mod projections;
mod revisions;
mod views;

pub(super) use account::*;
pub(super) use customer::*;
pub(super) use projections::*;
pub(super) use revisions::*;
pub(super) use views::*;

use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::prelude::*;
use std::rc::Rc;

/// The model, writing to `tables`; `BringForward` compacts an account by
/// itself past `after` events, if given.
pub(super) fn customers(tables: &Rc<Tables>, after: Option<u64>) -> Model {
    let directory = tables.clone();
    customers_with(tables, after, |model| {
        model.projection(move |_| Directory { tables: directory.clone() })
    })
    .build()
    .expect("the customers model")
}

/// The model, with the customers' directory `directory` adds.
pub(super) fn customers_with(
    tables: &Rc<Tables>,
    after: Option<u64>,
    directory: impl FnOnce(ModelBuilder) -> ModelBuilder,
) -> ModelBuilder {
    let (owners, bring, forget) = (tables.clone(), tables.clone(), tables.clone());
    let model = Model::builder("Bank")
        .aggregate(Customer)
        .aggregate(Account)
        .view(Summary)
        .view(Dashboard)
        .view(Ledger)
        .view(Holders);
    directory(model)
        .projection(move |_| Owners { tables: owners.clone() })
        .projection(|_| Cards)
        .stream(Card)
        .rewrite::<ForgetOwner>()
        .rewrite::<ForgetOwnerForGood>()
        .rewrite::<DeleteCustomer>()
        .rewrite::<DeleteAccount>()
        .rewrite::<Reassign>()
        .rewrite::<Overdraw>()
        .compaction(BringForward, move |_| Archive { tables: bring.clone(), after })
        .compaction(Forget, move |_| Archive { tables: forget.clone(), after: None })
}

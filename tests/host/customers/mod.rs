//! Rewrite.test.ts's model: customers and their accounts, the views built
//! from them (one fed by another view, one key fed by every account, one
//! keyed by a field of the event), projections into tables outside the
//! model and into a stream the model keeps, the rewrites and the
//! compactions.

mod account;
mod customer;
mod projections;
mod revisions;
mod views;

pub use account::*;
pub use customer::*;
pub use projections::*;
pub use revisions::*;
pub use views::*;

use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::prelude::*;
use std::rc::Rc;

/// The model, writing to `tables`; `BringForward` compacts an account by
/// itself past `after` events, if given.
pub fn customers(tables: &Rc<Tables>, after: Option<u64>) -> Model {
    let directory = tables.clone();
    customers_with(tables, after, |model| {
        model.projection_with(move |_| Directory {
            tables: directory.clone(),
        })
    })
    .build()
    .expect("the customers model")
}

/// The model, with the customers' directory `directory` adds.
pub fn customers_with(
    tables: &Rc<Tables>,
    after: Option<u64>,
    directory: impl FnOnce(ModelBuilder) -> ModelBuilder,
) -> ModelBuilder {
    let (owners, bring, forget) = (tables.clone(), tables.clone(), tables.clone());
    let model = Model::builder("Bank")
        .aggregate::<Customer>()
        .aggregate::<Account>()
        .view::<Summary>()
        .view::<Dashboard>()
        .view::<Ledger>()
        .view::<Holders>();
    directory(model)
        .projection_with(move |_| Owners {
            tables: owners.clone(),
        })
        .projection::<Cards>()
        .stream::<Card>()
        .rewrite::<ForgetOwner>()
        .rewrite::<ForgetOwnerForGood>()
        .rewrite::<DeleteCustomer>()
        .rewrite::<DeleteAccount>()
        .rewrite::<Reassign>()
        .rewrite::<Overdraw>()
        .compaction_with(move |_| BringForward {
            tables: bring.clone(),
            after,
        })
        .compaction_with(move |_| Forget {
            tables: forget.clone(),
        })
}

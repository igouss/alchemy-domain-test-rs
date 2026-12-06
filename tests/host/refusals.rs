//! A model the definition checks refuse is refused before a host is built,
//! by the model's `build`, with the `DefinitionError` a story gets:
//! Query.test.ts's and Projection.test.ts's refusals ("refuses ...") that
//! this port can express.

use alchemy_domain_test::host::{BuildError, Host};
use alchemy_domain_test::model::ModelBuilder;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};

use super::customers::{Account, Card, Cards, Customer, Ledger, Summary, Tables, customers_with};
use std::rc::Rc;

/// A query named `NAME` that answers nothing, waiting for what `waits` lists.
macro_rules! query {
    ($ty:ident, $name:literal) => {
        query!($ty, $name, |_waits| {});
    };
    ($ty:ident, $name:literal, |$waits:ident| $listed:block) => {
        #[derive(Default)]
        struct $ty;

        impl Query for $ty {
            const NAME: &'static str = $name;
            type Input = ();
            type Output = i64;
            type Rejection = Never;
            fn waits_for($waits: &mut Waits) $listed
        }

        impl Answers for $ty {
            fn answer(&self, (): &(), _: &Ask<'_>) -> Exit<i64, Never> {
                Exit::Success(0)
            }
        }
    };
}

// It waits for the projection `Cards`.
query!(Total, "Total", |waits| {
    waits.projection::<Cards>();
});
// It waits for the view `Ledger`.
query!(Unheld, "Unheld", |waits| {
    waits.view::<Ledger>();
});
// Named like the model's command.
query!(Deposit, "Deposit");
// Named like the model's view.
query!(Named, "Summary");

/// Why the model is refused.
fn refusal(builder: ModelBuilder) -> String {
    match builder.build() {
        Ok(_) => panic!("the model is refused"),
        Err(error) => error.to_string(),
    }
}

// Query.test.ts, "refuses a query that reads from a projection the model
// doesn't host".
#[test]
fn refuses_a_query_that_reads_from_a_projection_the_model_does_not_host() {
    let refused = refusal(
        Model::builder("QueryLonely")
            .aggregate::<Account>()
            .view::<Summary>()
            .query::<Total>(),
    );
    assert_eq!(
        refused,
        "the model QueryLonely is not well defined:\n  - Total waits for Cards, which is not in the Domain"
    );
}

// Query.test.ts, "refuses a model with a query named like one of its commands".
#[test]
fn refuses_a_model_with_a_query_named_like_one_of_its_commands() {
    let refused = refusal(
        Model::builder("QueryTwice")
            .aggregate::<Account>()
            .query::<Deposit>(),
    );
    assert_eq!(
        refused,
        "the model QueryTwice is not well defined:\n  - Two entities are named 'Deposit'"
    );
}

// Query.test.ts, "refuses a model with every query problem at once", but
// the paged query with no `success`, which cannot be declared (a paged
// query's row type is fixed).
#[test]
fn refuses_a_model_with_every_query_problem_at_once() {
    let refused = refusal(
        Model::builder("QueryBroken")
            .aggregate::<Account>()
            .view::<Summary>()
            .query::<Named>()
            .query::<Total>()
            .query::<Unheld>()
            .query::<Total>(),
    );
    assert_eq!(
        refused,
        "the model QueryBroken is not well defined:\n  - two queries are named Total\n  - Two entities are named 'Summary'\n  - Total waits for Cards, which is not in the Domain\n  - Unheld waits for Ledger, which is not in the Domain"
    );
}

#[test]
fn a_query_waits_for_what_the_model_holds() {
    let model = Model::builder("Held")
        .aggregate::<Account>()
        .view::<Summary>()
        .projection::<Cards>()
        .stream::<Card>()
        .query::<Total>()
        .build()
        .unwrap();
    // Nothing waits: every read is caught up as soon as a command returns.
    let host = Host::builder(model).build().unwrap();
    assert_eq!(host.query::<Total>(()).unwrap(), 0);
}

#[test]
fn refuses_a_model_that_lists_a_query_twice() {
    let refused = refusal(
        Model::builder("Broken")
            .aggregate::<Account>()
            .view::<Summary>()
            .projection::<Cards>()
            .stream::<Card>()
            .query::<Total>()
            .query::<Total>(),
    );
    assert_eq!(
        refused,
        "the model Broken is not well defined:\n  - two queries are named Total"
    );
}

/// A second writer of the `Card` stream.
#[derive(Default)]
struct AlsoCards;

impl Projection for AlsoCards {
    const NAME: &'static str = "AlsoCards";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Account>().writes::<Card>();
    }
}

impl Projects<Account> for AlsoCards {
    fn project(&self, _: &Input<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

#[test]
fn refuses_a_second_writer_for_one_stream() {
    let refused = refusal(
        Model::builder("Broken")
            .aggregate::<Account>()
            .view::<Summary>()
            .projection::<Cards>()
            .projection::<AlsoCards>()
            .stream::<Card>(),
    );
    assert_eq!(
        refused,
        "the model Broken is not well defined:\n  - Card has two writers, Cards and AlsoCards: a stream key has exactly one"
    );
}

/// The customers' directory, without following the customers' rewrites.
struct DirectoryWithout;

impl Projection for DirectoryWithout {
    const NAME: &'static str = "Directory";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Customer>();
    }
}

impl Projects<Customer> for DirectoryWithout {
    fn project(&self, _: &Input<'_, Customer>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

// Rewrite.test.ts, "fails to build when a projection a rewrite reaches has
// no rewrite handler": the model is sound, its handlers are not, so the
// host is refused as it builds them.
#[test]
fn refuses_to_build_when_a_projection_a_rewrite_reaches_has_no_rewrite_handler() {
    let tables = Rc::new(Tables::default());
    let model = customers_with(&tables, None, |model| {
        model.projection_with(|_| DirectoryWithout)
    })
    .build()
    .unwrap();
    let Err(BuildError::Refused(refused)) = Host::builder(model).build() else {
        panic!("the host is refused");
    };
    assert_eq!(
        refused.to_string(),
        "the model Bank is not well defined:\n  - DeleteCustomer changes events Directory is given, and Directory has no rewrite handler: implement Rewrites for it and list its source with `rewrites` (a rewrite that does nothing is still written down)"
    );
}

//! A model whose handlers are not sound is refused as the host builds them,
//! with the `DefinitionError` a story gets.

use alchemy_domain_test::host::{BuildError, Host};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};

use super::customers::{Customer, Tables, customers_with};
use std::rc::Rc;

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

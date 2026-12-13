//! A saga that dies must be asserted.

use super::{Onboard, SendEmail, Sent, Trial};
use alchemy_domain_test::saga::{SagaExpected, SagaStatus};
use alchemy_domain_test::{InMemory, Model, Story, story};

#[test]
#[story]
fn a_saga_that_dies_must_be_asserted() {
    let model = InMemory::new(
        Model::builder("Onboarding").aggregate(Trial).saga(Onboard, |_| Onboard).build().unwrap(),
    )
    .stub::<SendEmail>();
    let died = || {
        Story::new()
            .start(Onboard, "o-1", "sam@example.com".to_string())
            .call(SendEmail { to: "sam@example.com" })
            .die::<SendEmail>("socket closed")
    };
    let failed = died().outcome_on(&model).expect_err("the death is not asserted");
    assert_eq!(
        failed.reason(),
        "saga Onboard run o-1 died with socket closed, which no step asserts"
    );
    died().saga(Onboard, "o-1", SagaExpected::Died).check_on(&model);

    Story::new()
        .start(Onboard, "o-2", "sam@example.com".to_string())
        .saga(Onboard, "o-2", SagaStatus::Running)
        .call(SendEmail { to: "sam@example.com" })
        .succeed::<SendEmail>(Sent { id: "m-1" })
        .saga(Onboard, "o-2", SagaStatus::Completed("m-1"))
        .check_on(&model);
}

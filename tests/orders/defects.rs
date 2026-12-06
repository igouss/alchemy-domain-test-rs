//! A saga that dies must be asserted.

use super::{Onboard, SendEmail, Sent, Trial};
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::saga::SagaExpected;

#[test]
fn a_saga_that_dies_must_be_asserted() {
    let story = Story::new(
        Model::builder("Onboarding")
            .aggregate::<Trial>()
            .saga::<Onboard>()
            .build()
            .unwrap(),
    )
    .stub::<SendEmail>();
    let died = || {
        story
            .scenario()
            .start::<Onboard>("o-1", "sam@example.com".to_string())
            .call(|email: &SendEmail| email.to == "sam@example.com")
            .die::<SendEmail>("socket closed")
    };
    let failed = died().outcome().expect_err("the death is not asserted");
    assert_eq!(
        failed.reason(),
        "saga Onboard run o-1 died with socket closed, which no step asserts"
    );
    died().saga::<Onboard>("o-1", SagaExpected::Died).check();

    story
        .scenario()
        .start::<Onboard>("o-2", "sam@example.com".to_string())
        .saga::<Onboard>("o-2", SagaStatus::Running)
        .call::<SendEmail>(|_| true)
        .succeed::<SendEmail>(Sent { id: "m-1".into() })
        .saga::<Onboard>("o-2", SagaStatus::Completed("m-1".to_string()))
        .check();
}

//! How a report writes what failed: never a redacted value.

use super::{failure, in_memory};
use alchemy_domain_test::{Aggregate, Redacted, Story, Str, story};
use bank_domain::*;

/// Upstream: Story.test.ts "a report never prints a redacted value"
#[test]
#[story]
fn a_report_never_prints_a_redacted_value() {
    let a1 = Account::at("a-1");
    let open = || OpenAccount { account_id: "a-1", owner: "sam", tax_id: "123-45-6789" };
    let opened = |tax_id| AccountEvent::AccountOpened {
        customer_id: "sam".into(),
        owner: "sam".into(),
        tax_id: Redacted::new(Str::from(tax_id)),
    };
    Story::new()
        .provide(CurrentActor::Customer("sam"))
        .when(open())
        .then(&a1, [opened("123-45-6789")])
        .check_on(&in_memory());
    let failed = failure(
        &Story::new()
            .provide(CurrentActor::Customer("sam"))
            .when(open())
            .then(&a1, [opened("987-65-4321")]),
    );
    assert_eq!(
        failed.reason(),
        "Then: on Account/a-1\n  expected [AccountOpened { customer_id: \"sam\", owner: \"sam\", tax_id: <redacted> }]\n  actual   [AccountOpened { customer_id: \"sam\", owner: \"sam\", tax_id: <redacted> }]"
    );
    let printed = failed.to_string();
    assert!(!printed.contains("123-45") && !printed.contains("987-65"), "{printed}");
}

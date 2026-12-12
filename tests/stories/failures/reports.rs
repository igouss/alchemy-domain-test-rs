//! How a report writes what failed: in a dialect, and never a redacted
//! value.

use super::{failure, in_memory, opened, withdraw};
use alchemy_domain_test::dynamic::{Dialect, RustDialect, Term, Val};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// Shows values in angle brackets, and names groups in camel case.
struct Angled;

impl Dialect for Angled {
    fn show(&self, value: &Val) -> String {
        format!("<{value:?}>")
    }
    fn brief(&self, value: &Val) -> String {
        self::tag(value)
    }
    fn list(&self, shown: &[String]) -> String {
        format!("[{}]", shown.join(","))
    }
    fn term(&self, term: Term) -> &'static str {
        match term {
            Term::AnyOrder => "anyOrder",
            Term::AnyOrderBrief => "any",
            Term::AnyOrderStep => "Story.anyOrder(...)",
            other => RustDialect.term(other),
        }
    }
}

fn tag(value: &Val) -> String {
    format!("{value:?}").split(' ').next().unwrap_or_default().to_string()
}

#[test]
#[story]
fn a_dialect_writes_the_report() {
    let a1 = Account::at("a-1");
    let failed = failure(
        &Story::new()
            .dialect(Angled)
            .provide(CurrentActor::System("bank"))
            .given(
                &a1,
                [opened(), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
            )
            .when(withdraw(30))
            .then(
                &a1,
                [any_order([AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 60 }])],
            ),
    );
    assert_eq!(
        failed.reason(),
        "Then: on Account/a-1\n  expected [anyOrder(<MoneyWithdrawn { amount: 30, balance_after: 60 }>)]\n  actual   [<MoneyWithdrawn { amount: 30, balance_after: 70 }>]"
    );
    assert_eq!(
        failed.to_string(),
        [
            "Then: on Account/a-1",
            "  expected [anyOrder(<MoneyWithdrawn { amount: 30, balance_after: 60 }>)]",
            "  actual   [<MoneyWithdrawn { amount: 30, balance_after: 70 }>]",
            "",
            "  ✓ 1 Provide    CurrentActor",
            "  ✓ 2 Given      Account/a-1: AccountOpened, MoneyDeposited",
            "  ✓ 3 When       WithdrawMoney",
            "  ✗ 4 Then       Account/a-1: expected any(MoneyWithdrawn)",
            "                              got      MoneyWithdrawn",
            "  events so far",
            "    Account/a-1: AccountOpened → MoneyDeposited → MoneyWithdrawn",
        ]
        .join("\n")
    );
}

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

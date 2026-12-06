//! How a report writes what failed: in a dialect, and never a redacted
//! value.

use super::{deposited, failure, story, withdraw};
use alchemy_domain_test::dynamic::{Dialect, DynStory, RustDialect, Term};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

/// Shows values in angle brackets, and names groups in camel case.
struct Angled;

impl Dialect for Angled {
    fn show(&self, value: &dyn std::fmt::Debug) -> String {
        format!("<{value:?}>")
    }
    fn brief(&self, value: &dyn std::fmt::Debug) -> String {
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

fn tag(value: &dyn std::fmt::Debug) -> String {
    format!("{value:?}")
        .split(' ')
        .next()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_dialect_writes_the_report() {
    let a1 = Account::at("a-1");
    let failed = failure(
        story()
            .dialect(Angled)
            .scenario()
            .given(&a1, [deposited(100, 100)])
            .when(withdraw(30))
            .then(
                &a1,
                [any_order([AccountEvent::MoneyWithdrawn {
                    amount: 30.into(),
                    balance_after: 60.into(),
                }])],
            ),
    );
    assert_eq!(
        failed.reason(),
        "Then: on Account/a-1\n  expected [anyOrder(<MoneyWithdrawn { amount: 30, balance_after: 60 }>)]\n  actual   [<MoneyWithdrawn { amount: 30, balance_after: 70 }>]"
    );
    assert_eq!(
        failed.message(),
        [
            "Then: on Account/a-1",
            "  expected [anyOrder(<MoneyWithdrawn { amount: 30, balance_after: 60 }>)]",
            "  actual   [<MoneyWithdrawn { amount: 30, balance_after: 70 }>]",
            "",
            "  ✓ 1 Given      Account/a-1: MoneyDeposited",
            "  ✓ 2 When       WithdrawMoney",
            "  ✗ 3 Then       Account/a-1: expected any(MoneyWithdrawn)",
            "                              got      MoneyWithdrawn",
            "  events so far",
            "    Account/a-1: MoneyDeposited → MoneyWithdrawn",
        ]
        .join("\n")
    );
}

#[test]
fn a_report_never_prints_a_redacted_value_but_compares_it() {
    let a1 = Account::at("a-1");
    let open = || OpenAccount {
        account_id: "a-1".into(),
        owner: "sam".into(),
        tax_id: Redacted::new("123-45-6789".into()),
    };
    story()
        .scenario()
        .when(open())
        .then(
            &a1,
            [AccountEvent::AccountOpened {
                owner: "sam".into(),
                tax_id: Redacted::new("123-45-6789".into()),
            }],
        )
        .check();
    let failed = failure(story().scenario().when(open()).then(
        &a1,
        [AccountEvent::AccountOpened {
            owner: "sam".into(),
            tax_id: Redacted::new("987-65-4321".into()),
        }],
    ));
    assert_eq!(
        failed.reason(),
        "Then: on Account/a-1\n  expected [AccountOpened { owner: \"sam\", tax_id: <redacted> }]\n  actual   [AccountOpened { owner: \"sam\", tax_id: <redacted> }]"
    );
    let printed = failed.to_string();
    assert!(
        !printed.contains("123-45") && !printed.contains("987-65"),
        "{printed}"
    );
}

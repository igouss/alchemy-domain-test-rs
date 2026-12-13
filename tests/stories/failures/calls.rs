//! A step about a call that fits none of the calls made fails.

use super::{failure, withdraw};
use crate::opened::opened_by;
use alchemy_domain_test::message::Matches;
use alchemy_domain_test::{Aggregate, Story, story};
use bank_domain::*;

/// A pattern of a score's arguments: the account it scores, whatever the amount.
#[derive(Debug)]
struct OfAccount(&'static str);

impl Matches<Score> for OfAccount {
    fn matches(&self, score: &Score) -> bool {
        score.account_id == self.0
    }
}

#[test]
#[story]
fn a_call_step_that_fits_no_call_fails() {
    let a1 = Account::at("a-1");
    let base = || {
        Story::new()
            .provide(CurrentActor::System("bank"))
            .given(
                &a1,
                [
                    opened_by("sam"),
                    AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
                ],
            )
            .when(withdraw(60_000))
            .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
    };

    let failed = failure(&base().call(OfAccount("a-2")));
    assert_eq!(
        failed.reason(),
        "Call: no unmatched pending call to FraudCheck.score passes the check; pending: [Score { account_id: \"a-1\", amount: 60000 }]"
    );
    let failed = failure(&base().call(Score { account_id: "a-1", amount: 50_000 }));
    assert_eq!(
        failed.reason(),
        "Call: no unmatched pending call to FraudCheck.score passes the check; pending: [Score { account_id: \"a-1\", amount: 60000 }]"
    );

    let failed = failure(
        &base()
            .call(Score { account_id: "a-1", amount: 60_000 })
            .succeed_as::<Score>("x", Scored { risk: 1.0 }),
    );
    assert_eq!(failed.reason(), "Answer: no pending call is named \"x\"; named: none");

    let failed = failure(
        &base()
            .call(Score { account_id: "a-1", amount: 60_000 })
            .returned::<Score>(Scored { risk: 1.0 }),
    );
    assert_eq!(
        failed.reason(),
        "Returned: FraudCheck.score is stubbed; answer its calls with succeed, fail or die"
    );
}

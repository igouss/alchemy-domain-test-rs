//! A step about a call that fits none of the calls made fails: a check no
//! pending call passes, a tag no call has, an answer to a stubbed call
//! asserted as a real one's.

use super::{failure, withdraw};
use alchemy_domain_test::prelude::*;
use bank_domain::*;

#[test]
#[story]
fn a_call_step_that_fits_no_call_fails() {
    let a1 = Account::at("a-1");
    let base = || {
        Story::new()
            .given(&a1, [AccountEvent::MoneyDeposited { amount: 5000, balance_after: 5000 }])
            .when(withdraw(2000))
            .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 2000, balance_after: 3000 }])
    };

    let failed = failure(&base().call(|score: &Score| score.account_id == "a-2"));
    assert_eq!(
        failed.reason(),
        "Call: no unmatched pending call to FraudCheck.score passes the check; pending: [Score { account_id: \"a-1\", amount: 2000 }]"
    );

    let failed =
        failure(&base().call::<Score>(|_| true).succeed_as::<Score>("x", Scored { risk: 1 }));
    assert_eq!(failed.reason(), "Answer: no pending call is named \"x\"; named: none");

    let failed = failure(&base().call::<Score>(|_| true).returned::<Score>(Scored { risk: 1 }));
    assert_eq!(
        failed.reason(),
        "Returned: FraudCheck.score is stubbed; answer its calls with succeed, fail or die"
    );
}

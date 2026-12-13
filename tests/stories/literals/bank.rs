//! Stories over the bank with bare literals: a negative balance, a variable
//! beside literals, and a host's answers in `assert_eq!`.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::{Aggregate, InMemory, Story, story};
use bank_domain::*;

#[test]
#[story]
fn an_account_brought_forward_overdrawn_refuses_a_withdrawal() {
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [AccountEvent::BalanceBroughtForward {
                account: AccountState::Open(Open {
                    customer_id: "sam",
                    owner: "sam",
                    balance: -20,
                    frozen: None,
                    today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
                }),
            }],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 10 })
        .rejected(WithdrawRejection::InsufficientFunds { balance: -20, requested: 10 })
        .when(DepositMoney { account_id: "a-1", amount: 50 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 30 }])
        .replied(Balance { balance: 30 })
        .check_on(&InMemory::new(bank().unwrap()));
}

#[test]
#[story]
fn variables_stand_beside_literals() {
    let a1 = Account::at("a-1");
    let amount = Cents::new(30);
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" },
                AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
            ],
        )
        .when(WithdrawMoney { account_id: "a-1", amount })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount, balance_after: amount.get() + 40 }])
        .replied(Balance { balance: amount.get() + 40 })
        .check_on(&InMemory::new(bank().unwrap()));
}

#[test]
#[story]
fn a_host_answers_as_assert_eq_expects() {
    let host =
        Host::builder(bank().unwrap()).provide(CurrentActor::Customer("sam")).build().unwrap();
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" }).unwrap();
    for amount in [10, 20, 30] {
        host.send(DepositMoney { account_id: "a-1", amount: Cents::new(amount) }).unwrap();
    }
    block_on(host.settle()).unwrap();
    assert_eq!(
        host.query(AccountTotal, ForAccount { account: "a-1" }).unwrap(),
        Total { total: 60, movements: 3 }
    );
    assert_eq!(
        host.state(&Account::at("a-1")).unwrap(),
        AccountState::Open(Open {
            customer_id: "sam",
            owner: "sam",
            balance: 60,
            frozen: None,
            today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
        })
    );
}

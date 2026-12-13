//! An external call through a typed adapter: the runtime records its span and its metric.

use super::*;
use alchemy_domain_test::telemetry::Counter;
use alchemy_domain_test::{Aggregate, Story, story};

#[test]
#[story]
fn a_typed_adapter_records_its_calls_as_before() {
    let recorder = Recorder::new();
    let in_memory = InMemory::new(bank().unwrap())
        .adapter(|_: Score| async { Ok(Scored { risk: 0.1 }) })
        .telemetry(recorder.clone());
    let a1 = Account::at("a-1");
    Story::new()
        .provide(CurrentActor::System("bank"))
        .given(
            &a1,
            [
                opened_by("sam"),
                AccountEvent::MoneyDeposited { amount: 90_000, balance_after: 90_000 },
            ],
        )
        .when(WithdrawMoney { account_id: "a-1", amount: 60_000 })
        .then(&a1, [AccountEvent::MoneyWithdrawn { amount: 60_000, balance_after: 30_000 }])
        .call(Score { account_id: "a-1", amount: 60_000 })
        .returned::<Score>(Scored { risk: 0.1 })
        .check_on(&in_memory);

    let policy = one(&recorder, "Domain.policy FraudReview");
    assert_eq!(parent(&one(&recorder, "Domain.external FraudCheck.score")), Some(&policy.context));
    let called = [
        (DomainAttribute::System, "FraudCheck"),
        (DomainAttribute::Operation, "score"),
        (DomainAttribute::Outcome, "ok"),
    ];
    assert_eq!(recorder.counter(Counter::ExternalCalls, &called), 1);
}

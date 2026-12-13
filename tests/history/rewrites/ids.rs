//! A rewrite run from a policy or a saga, with no id given, is named by the
//! next id of its step, as a command the step sends would be.

use crate::opened::opened_by;
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus};
use alchemy_domain_test::{
    Aggregate, Effects, InMemory, Model, Policy, Reacts, Story, Trigger, story,
};
use bank_domain::*;
use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;

/// The ids of the rewrite runs a block's receipts named, in order.
type Ids = Rc<RefCell<Vec<String>>>;

/// Forgets the account's owner twice over.
#[derive(Saga)]
struct Forgetting;

/// Runs `Forgetting`, keeping its receipts' ids.
struct Forgetter(Ids);

impl Executes<Forgetting> for Forgetter {
    async fn run(&self, cx: Effects, account: String, (): ()) -> Result<(), Infallible> {
        for _ in 0..2 {
            let forget = ForgetOwner { customer_id: "sam".into() };
            if let Ok(receipt) = cx.rewrite(&Account::at(account.as_str()), forget).await {
                self.0.borrow_mut().push(receipt.rewrite_id);
            }
        }
        Ok(())
    }
}

/// Forgets the owner of each account a deposit reaches, keeping its receipts' ids.
#[derive(Clone, Policy)]
#[policy(sources(Account))]
struct ForgetOnDeposit(Ids);

impl Reacts<Account> for ForgetOnDeposit {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyDeposited { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let forget = ForgetOwner { customer_id: "sam".into() };
        if let Ok(receipt) = cx.rewrite(&Account::at(trigger.key.as_str()), forget).await {
            self.0.borrow_mut().push(receipt.rewrite_id);
        }
    }
}

#[test]
#[story]
fn a_rewrite_from_a_policy_or_a_saga_is_named_by_the_next_id_of_its_step() {
    let (by_saga, by_policy) = (Ids::default(), Ids::default());
    let (saga_ids, policy_ids) = (by_saga.clone(), by_policy.clone());
    let model = Model::builder("Accounts")
        .aggregate(Account)
        .rewrite::<ForgetOwner>()
        .saga(Forgetting, move |_| Forgetter(saga_ids.clone()))
        .policy(move |_| ForgetOnDeposit(policy_ids.clone()))
        .build()
        .expect("a model");
    let a1 = Account::at("a-1");
    Story::new()
        .given(&a1, [opened_by("sam")])
        .start(Forgetting, "a-1", ())
        .saga(Forgetting, "a-1", SagaStatus::Completed(()))
        .provide(CurrentActor::Customer("sam"))
        .when(DepositMoney { account_id: "a-1", amount: 5 })
        .then(&a1, [AccountEvent::MoneyDeposited { amount: 5, balance_after: 5 }])
        .check_on(&InMemory::new(model));
    assert_eq!(by_saga.borrow().as_slice(), ["saga Forgetting/a-1:1", "saga Forgetting/a-1:2"]);
    assert_eq!(
        by_policy.borrow().as_slice(),
        ["policy ForgetOnDeposit ← MoneyDeposited (Account/a-1#2):1"]
    );
}

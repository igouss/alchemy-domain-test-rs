//! Customers (upstream's Bank.story.test.ts): registering claims a username and opens a main
//! account, erasing removes the name from everything built from it, agents reassign accounts.

use super::{in_memory, opened};
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{Aggregate, Int, Redacted, Story, Str, story};
use bank_domain::*;
use std::collections::BTreeMap;

/// A customer registering under a username, with the tax id their main
/// account is opened under.
fn register(customer_id: &str, name: &str, username: &str) -> RegisterCustomer {
    RegisterCustomer {
        customer_id: customer_id.into(),
        name: name.into(),
        username: username.into(),
        tax_id: Redacted::new(format!("tax-{name}").into()),
    }
}

fn registered(name: &str, username: &str) -> CustomerEvent {
    CustomerEvent::CustomerRegistered {
        name: name.into(),
        username: username.into(),
        tax_id: Redacted::new(format!("tax-{name}").into()),
    }
}

/// The main account `MainAccountProvisioning` opens for a customer.
fn main_opened(customer_id: &str, name: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: customer_id.into(),
        owner: name.into(),
        tax_id: Redacted::new(format!("tax-{name}").into()),
    }
}

fn balances<const N: usize>(accounts: [(&str, i64); N]) -> BTreeMap<String, Int> {
    accounts
        .into_iter()
        .map(|(account, balance)| (account.to_string(), Int::new(balance)))
        .collect()
}

/// Upstream: cloudflare-domain Bank.story.test.ts "registering claims the username with it, then opens a main account"
#[test]
#[story]
fn registering_claims_the_username_with_it_then_opens_a_main_account() {
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(register("c-1", "sam", "sam"))
        .then(&Customer::at("c-1"), [registered("sam", "sam")])
        .then(&UsernameClaim::at("sam"), [ClaimEvent::UsernameClaimed { customer_id: "c-1" }])
        .then(&Account::at(main_account_id("c-1")), [main_opened("c-1", "sam")])
        .view_is(AccountSummary, "c-1-main", |summary| {
            summary.customer_id == Some(Str::new("c-1"))
                && summary.owner == Some(Str::new("sam"))
                && summary.balance == 0
                && !summary.frozen
        })
        .view_is(CustomerDashboard, "c-1", |dashboard| {
            dashboard.balances == balances([("c-1-main", 0)])
        })
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "erasing a customer removes their name from everything built from it"
#[test]
#[story]
fn erasing_a_customer_removes_their_name_from_everything_built_from_it() {
    let main = Account::at("c-1-main");
    let contact = ContactDetails::at("c-1");
    let sams = UsernameClaim::at("sam");
    let sealed = Sealed::in_test("c-1", "1 Main St");
    Story::new()
        .provide(CurrentActor::Customer("c-1"))
        .when(register("c-1", "sam", "sam"))
        .when(DepositMoney { account_id: "c-1-main", amount: 500 })
        .streamed(
            AccountCard,
            "c-1-main",
            [CardEvent::CardChanged {
                customer_id: "c-1",
                owner: "sam",
                balance: 500,
                frozen: false,
            }],
        )
        // The address is sealed under the customer's key as the command arrives.
        .when(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") })
        .then(&contact, [ContactEvent::AddressSet { address: sealed.clone() }])
        .query(
            CustomerAddress,
            OfCustomer { customer_id: "c-1" },
            AddressReply { address: Some("1 Main St") },
        )
        // The operator who handles the customer's request starts the erasure.
        .start(EraseCustomer, "c-1", ())
        .saga(EraseCustomer, "c-1", SagaStatus::Completed(()))
        // The customer and the claim on their username are gone.
        .state(&Customer::at("c-1"), CustomerState::New)
        .state(&sams, ClaimState::Free)
        // The account keeps what it did, without the name: its first event was rewritten.
        .then(
            &main,
            [
                AccountEvent::AccountOpened { customer_id: "c-1", owner: "", tax_id: "tax-sam" },
                AccountEvent::MoneyDeposited { amount: 500, balance_after: 500 },
            ],
        )
        .view_is(AccountSummary, "c-1-main", |summary| {
            summary.customer_id == Some(Str::new("c-1"))
                && summary.owner == Some(Str::default())
                && summary.balance == 500
        })
        .view_is(CustomerDashboard, "c-1", |dashboard| {
            dashboard.name.is_none() && dashboard.balances == balances([("c-1-main", 500)])
        })
        // The card that carried the name was removed from its stream.
        .streamed_nothing(AccountCard, "c-1-main")
        // The address is where it was, and no longer opens: its key was shredded.
        .state(&contact, Contact { address: Some(sealed) })
        .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, AddressReply { address: None })
        // Nothing leads to the customer by that username: someone else can take it.
        .provide(CurrentActor::Customer("c-2"))
        .when(register("c-2", "alex", "sam"))
        .then(&Customer::at("c-2"), [registered("alex", "sam")])
        .then(&sams, [ClaimEvent::UsernameClaimed { customer_id: "c-2" }])
        .then(&Account::at("c-2-main"), [main_opened("c-2", "alex")])
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "a taken username rejects the registration, and nothing is recorded"
#[test]
#[story]
fn a_taken_username_rejects_the_registration_and_nothing_is_recorded() {
    let c2 = Customer::at("c-2");
    Story::new()
        .given(&UsernameClaim::at("sam"), [ClaimEvent::UsernameClaimed { customer_id: "c-1" }])
        .provide(CurrentActor::Customer("c-2"))
        .when(register("c-2", "alex", "sam"))
        .rejected(RegistrationRejection::UsernameTaken)
        .then_nothing(&c2)
        .then_nothing(&Account::at(main_account_id("c-2")))
        // The customer can try again with another name.
        .when(register("c-2", "alex", "alex"))
        .then(&c2, [registered("alex", "alex")])
        .then(&UsernameClaim::at("alex"), [ClaimEvent::UsernameClaimed { customer_id: "c-2" }])
        .then(&Account::at(main_account_id("c-2")), [main_opened("c-2", "alex")])
        .check_on(&in_memory());
}

/// Upstream: cloudflare-domain Bank.story.test.ts "only agents reassign accounts, and the dashboards re-key"
#[test]
#[story]
fn only_agents_reassign_accounts_and_the_dashboards_re_key() {
    let a1 = Account::at("a-1");
    Story::new()
        .given(&Customer::at("c-1"), [registered("sam", "sam")])
        .given(&Customer::at("c-2"), [registered("alex", "alex")])
        .given(
            &a1,
            [opened("c-1"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }],
        )
        .view_is(CustomerDashboard, "c-1", |dashboard| {
            dashboard.balances == balances([("a-1", 100)])
        })
        .provide(CurrentActor::Customer("c-1"))
        .when(ChangeOwner { account_id: "a-1", customer_id: "c-2" })
        .rejected(ChangeOwnerRejection::NotPermitted)
        .provide(CurrentActor::Agent("support-7"))
        .when(ChangeOwner { account_id: "a-1", customer_id: "c-2" })
        .then(
            &a1,
            [AccountEvent::OwnerChanged {
                previous: "c-1",
                customer_id: "c-2",
                by: CurrentActor::Agent("support-7"),
            }],
        )
        .view_is(CustomerDashboard, "c-1", |dashboard| dashboard.balances.is_empty())
        .view_is(CustomerDashboard, "c-2", |dashboard| dashboard.total_balance() == 100)
        .check_on(&in_memory());
}

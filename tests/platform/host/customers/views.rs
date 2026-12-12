//! Rewrite.test.ts's views: an account's summary, a customer's dashboard fed by summaries, a ledger
//! of every account under one key, and holders keyed by a field of the event.

use alchemy_domain_test::prelude::*;
use std::collections::BTreeMap;

use super::{Account, AccountEvent, Customer, CustomerEvent};

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct AccountSummary {
    pub customer_id: String,
    pub owner: String,
    pub balance: i64,
}

/// One account, keyed by it. It emits each event that changes it, for the
/// dashboard and the projections it feeds.
pub struct Summary;

impl View for Summary {
    const NAME: &'static str = "Summary";
    type State = AccountSummary;
    type Event = AccountEvent;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Summary {
    fn fold(mut summary: AccountSummary, fold: &Fold<'_, Account>) -> AccountSummary {
        match fold.event {
            AccountEvent::Opened { customer_id, owner } => {
                summary.customer_id.clone_from(customer_id);
                summary.owner.clone_from(owner);
            }
            AccountEvent::Deposited { balance, .. } => summary.balance = *balance,
            AccountEvent::BroughtForward { state } => {
                summary = AccountSummary {
                    customer_id: state.customer_id.clone(),
                    owner: state.owner.clone(),
                    balance: state.balance,
                };
            }
            AccountEvent::Noted { .. } => {}
        }
        summary
    }

    fn emit(fold: &Fold<'_, Account>, _: &AccountSummary, _: &AccountSummary) -> Vec<AccountEvent> {
        match fold.event {
            AccountEvent::Noted { .. } => Vec::new(),
            changed => vec![changed.clone()],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct CustomerDashboard {
    pub name: String,
    pub owners: BTreeMap<String, String>,
    pub balances: BTreeMap<String, i64>,
}

/// A customer's accounts: fed by the customer and by every one of their
/// accounts' summaries.
pub struct Dashboard;

impl View for Dashboard {
    const NAME: &'static str = "Dashboard";
    type State = CustomerDashboard;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Customer>().from::<Emitted<Summary>>();
    }
}

impl Folds<Customer> for Dashboard {
    fn fold(mut dashboard: CustomerDashboard, fold: &Fold<'_, Customer>) -> CustomerDashboard {
        let CustomerEvent::Registered { name } = fold.event;
        dashboard.name.clone_from(name);
        dashboard
    }
}

impl Folds<Emitted<Summary>> for Dashboard {
    fn keys(_: &Ref<Emitted<Summary>>, _: &AccountEvent, summary: &AccountSummary) -> Vec<To> {
        if summary.customer_id.is_empty() {
            Vec::new()
        } else {
            vec![To::key(summary.customer_id.clone())]
        }
    }

    fn fold(
        mut dashboard: CustomerDashboard,
        fold: &Fold<'_, Emitted<Summary>>,
    ) -> CustomerDashboard {
        let account = fold.source.id().to_string();
        (dashboard.owners).insert(account.clone(), fold.state.owner.clone());
        dashboard.balances.insert(account, fold.state.balance);
        dashboard
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Totals {
    pub total: i64,
    pub notes: u32,
    pub owners: BTreeMap<String, String>,
}

/// Every account at once: one key, `all`, fed by many instances.
pub struct Ledger;

impl View for Ledger {
    const NAME: &'static str = "Ledger";
    type State = Totals;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Ledger {
    fn keys(_: &Ref<Account>, _: &AccountEvent, (): &()) -> Vec<To> {
        vec![To::key("all")]
    }

    fn fold(mut ledger: Totals, fold: &Fold<'_, Account>) -> Totals {
        let account = fold.source.id().to_string();
        match fold.event {
            AccountEvent::Opened { owner, .. } => {
                ledger.owners.insert(account, owner.clone());
            }
            AccountEvent::Deposited { amount, .. } => ledger.total += amount,
            AccountEvent::Noted { .. } => ledger.notes += 1,
            // What the events it replaces added: a key that holds them never folds it.
            AccountEvent::BroughtForward { state } => {
                ledger.total += state.balance;
                ledger.notes += state.notes;
                ledger.owners.insert(account, state.owner.clone());
            }
        }
        ledger
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct AccountHolders {
    pub owners: BTreeMap<String, String>,
}

/// A customer's accounts, read from the accounts themselves: an event's own
/// field picks the key.
pub struct Holders;

impl View for Holders {
    const NAME: &'static str = "Holders";
    type State = AccountHolders;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Holders {
    fn keys(_: &Ref<Account>, event: &AccountEvent, (): &()) -> Vec<To> {
        match event {
            AccountEvent::Opened { customer_id, .. } => vec![To::key(customer_id.clone())],
            AccountEvent::BroughtForward { state } => vec![To::key(state.customer_id.clone())],
            _ => Vec::new(),
        }
    }

    fn fold(mut holders: AccountHolders, fold: &Fold<'_, Account>) -> AccountHolders {
        let account = fold.source.id().to_string();
        match fold.event {
            AccountEvent::Opened { owner, .. } => {
                holders.owners.insert(account, owner.clone());
            }
            AccountEvent::BroughtForward { state } => {
                holders.owners.insert(account, state.owner.clone());
            }
            _ => {}
        }
        holders
    }
}

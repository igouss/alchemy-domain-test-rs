//! Stories of what a client does and sees, on drivers of systems that are not event-sourced and
//! on an event-sourced model in memory: the CRUD and model banks they share are here.

mod both;
mod drivers;
mod reports;

use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::query::{Page, PageOptions, PageRequest};
use alchemy_domain_test::{Defect, Exit, InMemory, Int, Redacted, Str, Timestamp, story};
use bank_domain::*;
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::future::ready;

/// An account as a CRUD bank's table row holds it: no history, only now.
#[derive(Clone, Debug, Default)]
struct AccountRow {
    /// Who opened it: none until it is open.
    customer_id: Option<Str>,
    owner: Str,
    balance: Int,
    /// How many changes the row has had, as a version column counts them.
    version: u64,
}

/// A bank kept in two tables, as a SQL service would keep it: the accounts
/// and the ledger of movements. Nothing is event-sourced.
#[derive(Default)]
struct CrudBank {
    accounts: BTreeMap<String, AccountRow>,
    ledger: BTreeMap<String, LedgerRow>,
}

impl CrudBank {
    /// Record a movement on an account, as its next version.
    fn moved(&mut self, account: &Str, kind: MovementKind, amount: Cents, balance: Int) {
        let row = self.accounts.entry(account.to_string()).or_default();
        row.balance = balance;
        row.version += 1;
        let id = format!("Account/{account}:{}", row.version);
        self.ledger.insert(id.clone(), LedgerRow { id, account: account.clone(), kind, amount });
    }

    fn account(&self, account: &Str) -> AccountRow {
        self.accounts.get(&account.to_string()).cloned().unwrap_or_default()
    }
}

impl AccountRow {
    /// Whether the caller may act on the account: as the bank's, any open
    /// account; as a customer, only their own.
    fn open_for(&self, services: &Services) -> Result<(), Refusal> {
        match (&self.customer_id, services.get::<CurrentActor>()) {
            (None, _) => Err(Refusal::NotOpen),
            (Some(owner), Some(CurrentActor::Customer(caller))) if caller != owner => {
                Err(Refusal::NotOwner)
            }
            (Some(_), _) => Ok(()),
        }
    }
}

/// The CRUD bank, behind the bank's own commands and queries.
fn crud_bank() -> AppDriver<CrudBank> {
    AppDriver::default()
}

impl App for CrudBank {
    type Config = ();
    type Commands = (OpenAccount, DepositMoney, WithdrawMoney);
    type Queries = (AccountTotal, AccountMovements);

    fn start((): &()) -> impl Future<Output = Result<CrudBank, Defect>> {
        ready(Ok(CrudBank::default()))
    }
}

impl Sends<OpenAccount> for CrudBank {
    fn send(
        &mut self,
        open: OpenAccount,
        services: &Services,
    ) -> impl Future<Output = Exit<(), OpenRejection>> {
        let row = self.accounts.entry(open.account_id.to_string()).or_default();
        ready(match services.get::<CurrentActor>() {
            _ if row.customer_id.is_some() => Exit::Failure(OpenRejection::AlreadyOpen),
            Some(CurrentActor::Customer(customer)) => {
                row.customer_id = Some(customer.clone());
                row.owner = open.owner;
                row.version += 1;
                Exit::Success(())
            }
            _ => Exit::Failure(OpenRejection::NotACustomer),
        })
    }
}

impl Sends<DepositMoney> for CrudBank {
    fn send(
        &mut self,
        deposit: DepositMoney,
        services: &Services,
    ) -> impl Future<Output = Exit<Balance, DepositRejection>> {
        let refused = self.account(&deposit.account_id).open_for(services);
        ready(if let Err(refusal) = refused {
            Exit::Failure(refusal.into())
        } else if deposit.amount > Cents::new(10_000) {
            Exit::Failure(DepositRejection::TooLarge { max: Cents::new(10_000) })
        } else {
            let balance = self.account(&deposit.account_id).balance + deposit.amount;
            self.moved(&deposit.account_id, MovementKind::Deposit, deposit.amount, balance);
            Exit::Success(Balance { balance })
        })
    }
}

impl Sends<WithdrawMoney> for CrudBank {
    fn send(
        &mut self,
        withdraw: WithdrawMoney,
        services: &Services,
    ) -> impl Future<Output = Exit<Balance, WithdrawRejection>> {
        let account = self.account(&withdraw.account_id);
        ready(if let Err(refusal) = account.open_for(services) {
            Exit::Failure(refusal.into())
        } else if withdraw.amount > account.balance {
            Exit::Failure(WithdrawRejection::InsufficientFunds {
                balance: account.balance,
                requested: withdraw.amount,
            })
        } else {
            let balance = account.balance - withdraw.amount;
            self.moved(&withdraw.account_id, MovementKind::Withdrawal, withdraw.amount, balance);
            Exit::Success(Balance { balance })
        })
    }
}

impl Asks<AccountTotal> for CrudBank {
    fn ask(
        &mut self,
        input: ForAccount,
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Total, Infallible>> {
        let rows: Vec<&LedgerRow> =
            (self.ledger.values()).filter(|row| row.account == input.account).collect();
        ready(Exit::Success(Total {
            total: rows.iter().map(|row| row.amount.get()).sum(),
            movements: rows.len(),
        }))
    }
}

impl Asks<AccountMovements> for CrudBank {
    fn ask(
        &mut self,
        input: ForAccount,
        page: &PageOptions,
        services: &Services,
    ) -> impl Future<Output = Exit<Page<LedgerRow>, NotYourAccount>> {
        let owner = self.account(&input.account).customer_id;
        ready(
            if let (Some(CurrentActor::Customer(caller)), Some(owner)) =
                (services.get::<CurrentActor>(), owner)
                && *caller != owner
            {
                Exit::Failure(NotYourAccount { account: input.account })
            } else {
                Exit::Success(page_of(&self.ledger, &input.account, &page.request(2, 3)))
            },
        )
    }
}

/// A page of an account's ledger rows, by id, two a page and three at most: keyset paging,
/// the cursor being the last row's id while more rows follow.
fn page_of(
    ledger: &BTreeMap<String, LedgerRow>,
    account: &Str,
    page: &PageRequest,
) -> Page<LedgerRow> {
    let rows: Vec<&LedgerRow> = (ledger.values())
        .filter(|row| {
            row.account == *account && page.after.as_ref().is_none_or(|after| row.id > *after)
        })
        .collect();
    let take = usize::try_from(page.take).unwrap_or(usize::MAX);
    let entries: Vec<LedgerRow> = rows.iter().take(take).map(|row| (*row).clone()).collect();
    let cursor = (rows.len() > take).then(|| entries.last().map(|row| row.id.clone())).flatten();
    Page { entries, cursor }
}

/// The event-sourced bank in memory, its fraud checks scoring every withdrawal as safe.
#[story]
fn model_bank() -> InMemory {
    InMemory::new(bank().unwrap()).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) })
}

fn open(account: &str, owner: &str) -> OpenAccount {
    OpenAccount {
        account_id: account.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

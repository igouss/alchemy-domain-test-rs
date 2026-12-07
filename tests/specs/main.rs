//! Stories of what a client does and sees, run on drivers of systems that
//! are not event-sourced (apps driven through their own ports), and on an
//! event-sourced model in memory; the same story on both.

mod both;
mod drivers;
mod reports;

use alchemy_domain_test::driver::{App, AppDriver, Asks, Sends};
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageOptions, Take};
use bank_domain::*;
use std::collections::BTreeMap;
use std::future::ready;

/// An account as a CRUD bank's table row holds it: no history, only now.
#[derive(Clone, Debug, Default)]
struct AccountRow {
    owner: Option<Str>,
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
    fn moved(&mut self, account: &Str, kind: MovementKind, amount: Int, balance: Int) {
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
        _: &Services,
    ) -> impl Future<Output = Exit<(), AlreadyOpen>> {
        let row = self.accounts.entry(open.account_id.to_string()).or_default();
        ready(if row.owner.is_some() {
            Exit::Failure(AlreadyOpen)
        } else {
            row.owner = Some(open.owner);
            row.version += 1;
            Exit::Success(())
        })
    }
}

impl Sends<DepositMoney> for CrudBank {
    fn send(
        &mut self,
        deposit: DepositMoney,
        _: &Services,
    ) -> impl Future<Output = Exit<Balance, DepositRejection>> {
        ready(if deposit.amount > 10_000 {
            Exit::Failure(DepositRejection::TooLarge { max: 10_000.into() })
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
        ready(
            if let Some(CurrentActor::Customer(customer)) = services.get::<CurrentActor>()
                && account.owner.as_ref() != Some(customer)
            {
                Exit::Failure(WithdrawRejection::NotOwner)
            } else if withdraw.amount > account.balance {
                Exit::Failure(WithdrawRejection::InsufficientFunds {
                    balance: account.balance,
                    requested: withdraw.amount,
                })
            } else {
                let balance = account.balance - withdraw.amount;
                self.moved(
                    &withdraw.account_id,
                    MovementKind::Withdrawal,
                    withdraw.amount,
                    balance,
                );
                Exit::Success(Balance { balance })
            },
        )
    }
}

impl Asks<AccountTotal> for CrudBank {
    fn ask(
        &mut self,
        input: ForAccount,
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<Total, Never>> {
        let rows: Vec<&LedgerRow> =
            (self.ledger.values()).filter(|row| row.account == input.account).collect();
        ready(Exit::Success(Total {
            total: rows.iter().map(|row| row.amount).sum(),
            movements: rows.len(),
        }))
    }
}

/// Two movements a page, three at most.
const MOVEMENTS: Take = Take { default: 2, max: 3 };

impl Asks<AccountMovements> for CrudBank {
    fn ask(
        &mut self,
        input: ForAccount,
        page: &PageOptions,
        services: &Services,
    ) -> impl Future<Output = Exit<Page<LedgerRow>, NotYourAccount>> {
        let owner = self.account(&input.account).owner;
        ready(
            if let (Some(CurrentActor::Customer(caller)), Some(owner)) =
                (services.get::<CurrentActor>(), owner)
                && *caller != owner
            {
                Exit::Failure(NotYourAccount { account: input.account })
            } else {
                Exit::Success(page_of(&self.ledger, &input.account, page))
            },
        )
    }
}

/// A page of an account's ledger rows, by id: keyset paging, the cursor
/// being the last row's id while more rows follow.
fn page_of(
    ledger: &BTreeMap<String, LedgerRow>,
    account: &Str,
    page: &PageOptions,
) -> Page<LedgerRow> {
    let rows: Vec<&LedgerRow> = (ledger.values())
        .filter(|row| {
            row.account == *account && page.after.as_ref().is_none_or(|after| row.id > *after)
        })
        .collect();
    let take = usize::try_from(MOVEMENTS.clamp(page.take)).unwrap_or(usize::MAX);
    let entries: Vec<LedgerRow> = rows.iter().take(take).map(|row| (*row).clone()).collect();
    let cursor = (rows.len() > take).then(|| entries.last().map(|row| row.id.clone())).flatten();
    Page { entries, cursor }
}

/// The event-sourced bank in memory, its fraud checks scoring every withdrawal as safe.
fn model_bank() -> InMemory {
    InMemory::new(bank()).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
}

fn open(account: &str, owner: &str) -> OpenAccount {
    OpenAccount {
        account_id: account.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney { account_id: account.into(), amount: amount.into() }
}

fn withdraw(account: &str, amount: i64) -> WithdrawMoney {
    WithdrawMoney { account_id: account.into(), amount: amount.into() }
}

fn balance(balance: i64) -> Balance {
    Balance { balance: balance.into() }
}

fn of(account: &str) -> ForAccount {
    ForAccount { account: account.into() }
}

fn customer(name: &str) -> CurrentActor {
    CurrentActor::Customer(name.into())
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

fn add(id: &str, title: &str) -> todo_service::AddTodo {
    todo_service::AddTodo { id: id.into(), title: title.into() }
}

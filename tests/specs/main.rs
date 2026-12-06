//! Specs: implementation-agnostic given / when / then, run against drivers
//! of systems that are not event-sourced, and against an event-sourced
//! model through a `HostDriver`; the same spec against both.

mod both;
mod drivers;
mod reports;

use alchemy_domain_test::driver::HandlerDriver;
use alchemy_domain_test::host::Host;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::query::{Page, PageRequest, Take};
use bank_domain::*;
use std::collections::BTreeMap;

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
        self.ledger.insert(
            id.clone(),
            LedgerRow {
                id,
                account: account.clone(),
                kind,
                amount,
            },
        );
    }

    fn account(&self, account: &Str) -> AccountRow {
        self.accounts
            .get(&account.to_string())
            .cloned()
            .unwrap_or_default()
    }
}

/// The CRUD bank, behind the bank's own commands and queries.
fn crud_bank() -> HandlerDriver<CrudBank> {
    DriverBuilder::new(CrudBank::default)
        .command::<OpenAccount>(|bank, open, _| {
            let row = bank
                .accounts
                .entry(open.account_id.to_string())
                .or_default();
            if row.owner.is_some() {
                return Exit::Failure(AlreadyOpen);
            }
            row.owner = Some(open.owner);
            row.version += 1;
            Exit::Success(())
        })
        .command::<DepositMoney>(|bank, deposit, _| {
            if deposit.amount > 10_000 {
                return Exit::Failure(DepositRejection::TooLarge { max: 10_000.into() });
            }
            let balance = bank.account(&deposit.account_id).balance + deposit.amount;
            bank.moved(
                &deposit.account_id,
                MovementKind::Deposit,
                deposit.amount,
                balance,
            );
            Exit::Success(Balance { balance })
        })
        .command::<WithdrawMoney>(|bank, withdraw, services| {
            let account = bank.account(&withdraw.account_id);
            if let Some(CurrentActor::Customer(customer)) = services.get::<CurrentActor>()
                && account.owner.as_ref() != Some(customer)
            {
                return Exit::Failure(WithdrawRejection::NotOwner);
            }
            if withdraw.amount > account.balance {
                return Exit::Failure(WithdrawRejection::InsufficientFunds {
                    balance: account.balance,
                    requested: withdraw.amount,
                });
            }
            let balance = account.balance - withdraw.amount;
            bank.moved(
                &withdraw.account_id,
                MovementKind::Withdrawal,
                withdraw.amount,
                balance,
            );
            Exit::Success(Balance { balance })
        })
        .query::<AccountTotal>(|bank, input, _| {
            let rows: Vec<&LedgerRow> = (bank.ledger.values())
                .filter(|row| row.account == input.account)
                .collect();
            Exit::Success(Total {
                total: rows.iter().map(|row| row.amount).sum(),
                movements: rows.len(),
            })
        })
        .paged_query::<AccountMovements>(
            Take { default: 2, max: 3 },
            |bank, input, page, services| {
                let owner = bank.account(&input.account).owner;
                if let (Some(CurrentActor::Customer(caller)), Some(owner)) =
                    (services.get::<CurrentActor>(), owner)
                    && *caller != owner
                {
                    return Exit::Failure(NotYourAccount {
                        account: input.account,
                    });
                }
                Exit::Success(page_of(&bank.ledger, &input.account, page))
            },
        )
        .build()
        .expect("one handler each")
}

/// A page of an account's ledger rows, by id: keyset paging, the cursor
/// being the last row's id while more rows follow.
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
    let cursor = (rows.len() > take)
        .then(|| entries.last().map(|row| row.id.clone()))
        .flatten();
    Page { entries, cursor }
}

/// The event-sourced bank, a fresh host each run, its fraud checks scoring every withdrawal as safe.
fn model_bank() -> HostDriver {
    HostDriver::with(|| {
        Host::builder(bank()).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
    })
}

fn open(account: &str, owner: &str) -> OpenAccount {
    OpenAccount {
        account_id: account.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}

fn withdraw(account: &str, amount: i64) -> WithdrawMoney {
    WithdrawMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}

fn balance(balance: i64) -> Balance {
    Balance {
        balance: balance.into(),
    }
}

fn of(account: &str) -> ForAccount {
    ForAccount {
        account: account.into(),
    }
}

fn customer(name: &str) -> CurrentActor {
    CurrentActor::Customer(name.into())
}

fn at(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("a time")
}

fn add(id: &str, title: &str) -> todo_service::AddTodo {
    todo_service::AddTodo {
        id: id.into(),
        title: title.into(),
    }
}

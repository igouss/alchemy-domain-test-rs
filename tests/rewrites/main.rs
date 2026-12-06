//! Rewrites and compactions: upstream's Rewrite.test.ts and Books.test.ts.
//! The helpers the topics share are here.

mod compacting;
mod revisions;
mod rewriting;
mod stream_writes;

use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn story() -> Story {
    Story::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

fn deposited(amount: i64, balance_after: i64) -> AccountEvent {
    AccountEvent::MoneyDeposited {
        amount: amount.into(),
        balance_after: balance_after.into(),
    }
}

fn deposit(account: &str, amount: i64) -> DepositMoney {
    DepositMoney {
        account_id: account.into(),
        amount: amount.into(),
    }
}

fn forget_sam() -> ForgetOwner {
    ForgetOwner {
        owner: "sam".into(),
    }
}

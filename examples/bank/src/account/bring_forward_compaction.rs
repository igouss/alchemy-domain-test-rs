use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::prelude::*;

/// Replaces an account's history with one event that carries its state.
#[derive(Debug)]
pub struct BringForward;

impl Compaction for BringForward {
    const NAME: &'static str = "BringForward";
    type Aggregate = Account;

    fn rollup(account: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BalanceBroughtForward {
            owner: account.owner.clone(),
            balance: account.balance,
            flagged: account.flagged,
        }]
    }
}

impl Compacts<BringForward> for BringForward {}

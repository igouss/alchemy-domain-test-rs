use super::{Account, AccountEvent, AccountState};
use alchemy_domain_test::Block;
use alchemy_domain_test::rewrite::{Compaction, Compacts};

/// Replaces an account's history with one event that carries its state.
#[derive(Debug, Block)]
pub struct BringForward;

impl Compaction for BringForward {
    type Aggregate = Account;

    fn rollup(account: &AccountState, _: &str, _: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BalanceBroughtForward { account: account.clone() }]
    }
}

impl Compacts<BringForward> for BringForward {}

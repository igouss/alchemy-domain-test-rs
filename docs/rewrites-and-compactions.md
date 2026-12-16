Up: [README.md](../README.md)

## Rewrites and compactions

Events are history, but history sometimes has to change: personal data removed, or what should never have been
stored corrected. A **rewrite** changes the events an instance has recorded, given each with its envelope, and
the model follows: the instance's state is refolded and every view rebuilt. A **compaction** replaces an
instance's history with a roll-up of its state, handing what it replaces to an archive. <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::message::Variants;
# use alchemy_domain_test::rewrite::{Compaction, Compacts, Rewrite};
# use bank_domain::{Account, AccountEvent, AccountHolder, AccountState, DeleteAccount, Holder, Open, Today};
# fn opened(owner: &str) -> AccountEvent {
#     AccountEvent::AccountOpened { customer_id: owner.into(), owner: owner.into(), tax_id: Redacted::new(format!("tax-{owner}").into()) }
# }
# #[story]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
#[derive(Clone, Debug, PartialEq, Message, Block)]   // a rewrite and a compaction are named by `#[derive(Block)]`
pub struct ForgetOwner { pub customer_id: String }

impl Rewrite for ForgetOwner {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =              // the variants it may change
        variants![AccountEvent::AccountOpened, AccountEvent::BalanceBroughtForward];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::AccountOpened { customer_id, tax_id, .. } if *customer_id == self.customer_id => {
                AccountEvent::AccountOpened { customer_id: customer_id.clone(), owner: String::new(), tax_id: tax_id.clone() }
            }
            AccountEvent::BalanceBroughtForward { account: AccountState::Open(open) } if open.customer_id == self.customer_id => {
                AccountEvent::BalanceBroughtForward { account: AccountState::Open(Open { owner: String::new(), ..open.clone() }) }
            }
            other => other.clone(),
        })
    }
}

#[derive(Debug, Block)]
pub struct BringForward;

impl Compaction for BringForward {
    type Aggregate = Account;
    fn rollup(account: &AccountState, _id: &str, _version: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::BalanceBroughtForward { account: account.clone() }]   // the whole state
    }
}

impl Compacts<BringForward> for BringForward {}  // archives nowhere; another type's `archive` keeps what it replaces

let bank = Model::builder("Bank")
#   .aggregate(Account)
#   .view(AccountHolder)
    .rewrite::<ForgetOwner>()                    // a rewrite's value is its input: named by type
    .rewrite::<DeleteAccount>()                  // const DELETES: bool = true;
    .compaction(BringForward, |_| BringForward)  // or |r| Archive { bucket: r.shared() }, built per run
    .build()?;

let sam = Account::at("sam-1");
Story::new()
    .given(&sam, [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
    .rewrite(&sam, ForgetOwner { customer_id: "sam" })
    .view(AccountHolder, "sam-1", Holder { owner: Some(String::new()), balance: 100, folded: 2 })
    .compact(&sam, BringForward)
    .then(&sam, [AccountEvent::BalanceBroughtForward {
        account: AccountState::Open(Open {
            customer_id: "sam",
            owner: "",
            balance: 100,
            frozen: None,
            today: Today { day: "2026-01-01T00:00:00Z", withdrawn: 0 },
        }),
    }])
    .check_on(&InMemory::new(bank));
# Ok(())
# }
```

- A rewrite is refused when the refolded state breaks one of the aggregate's invariants; a compaction when folding
  its roll-up does not give the state back. Either refusal changes nothing. <!-- test: tests/history/rewrites/rewriting.rs::a_rewrite_that_breaks_an_invariant_fails_the_story --> <!-- test: tests/history/rewrites/compacting.rs::a_compaction_that_would_lose_state_fails_the_story -->
- Sequence numbers never change: a removed event leaves a gap. <!-- test: tests/history/rewrites/rewriting.rs::a_removed_event_leaves_a_gap_and_the_instance_keeps_its_version -->
- A projection is handed every input a rewrite changed, and must follow each source a rewrite reaches
  (`Rewrites<S>`): one that does not refuses the model before a story's first step. <!-- test: tests/history/rewrites/rewriting.rs::a_projection_a_rewrite_reaches_without_a_rewrite_handler_refuses_the_story -->
- Policies and sagas are never told: what they did has happened. <!-- test: tests/history/rewrites/books.rs::a_policy_is_not_told_of_a_rewrite_of_the_event_it_reacted_to -->
- A rewrite run is named by an id, and runs once under it. <!-- test: tests/platform/host/rewrites.rs::a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time -->
- The roll-up is the declaration's (`Compaction::rollup`); where the events go is the implementation's
  (`Compacts<C>`, built per run with the run's resources).

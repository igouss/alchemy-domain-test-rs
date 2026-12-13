Up: [README.md](../README.md)

## Rewrites and compactions

A rewrite changes the events an instance has already recorded: to remove personal data, or to correct what
should never have been stored. <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection --> Its value is its input; `event` keeps (`Some` of the same event), replaces
(`Some` of another) or removes (`None`) each stored event of the variants it `CHANGES` (every one, unless said
otherwise), given its envelope; it keeps the others: <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection --> <!-- test: tests/history/rewrites/changes.rs::a_rewrite_hands_its_event_only_the_variants_it_changes_and_every_one_by_default -->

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
pub struct ForgetOwner { pub customer_id: Str }

impl Rewrite for ForgetOwner {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =              // upstream's `events`: the variants it may change
        variants![AccountEvent::AccountOpened, AccountEvent::BalanceBroughtForward];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        Some(match event {
            AccountEvent::AccountOpened { customer_id, tax_id, .. } if *customer_id == self.customer_id => {
                AccountEvent::AccountOpened { customer_id: customer_id.clone(), owner: Str::default(), tax_id: tax_id.clone() }
            }
            AccountEvent::BalanceBroughtForward { account: AccountState::Open(open) } if open.customer_id == self.customer_id => {
                AccountEvent::BalanceBroughtForward { account: AccountState::Open(Open { owner: Str::default(), ..open.clone() }) }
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
    .view(AccountHolder, "sam-1", Holder { owner: Some(Str::default()), balance: 100, folded: 2 })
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

- A rewrite refolds the instance's state from its kept events. <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection --> Sequence numbers never change: a removed event
  leaves a gap, and the next commit continues from the version. <!-- test: tests/history/rewrites/rewriting.rs::a_removed_event_leaves_a_gap_and_the_instance_keeps_its_version --> If the state breaks one of the aggregate's
  `invariants()`, nothing changes and it is refused with `InvariantBroken` (the story fails `Rewrite: X would
  leave Account/a-1 breaking its invariant 'NeverOverdrawn'`). <!-- test: tests/history/rewrites/rewriting.rs::a_rewrite_that_breaks_an_invariant_fails_the_story --> A delete (`DELETES`) removes every event, the
  state and the commands scheduled on the instance, and keeps the version; it breaks no invariant. <!-- test: tests/platform/host/rewrites.rs::deleting_an_instance_removes_it_from_every_view_and_projection --> <!-- test: tests/platform/host/rewrites.rs::deleting_an_instance_removes_the_commands_scheduled_on_it --> <!-- test: tests/history/rewrites/deletes.rs::a_delete_breaks_no_invariant_where_a_rewrite_leaving_the_same_state_is_refused -->
- Then every view is rebuilt from the events as they are now, including the copies of events a compaction
  removed. <!-- test: tests/history/rewrites/compacting.rs::a_rewrite_after_a_compaction_reaches_what_the_views_kept --> Each projection is handed every input that changed (`Rewrites<S>`, listed in its `Rewrites`
  as in its `Sources`), as upstream's in-memory platform takes a rewrite's revisions (InMemory.ts `reviseIntake`,
  Kernel.ts `projectionRewrites`): an input whose event, source state or routes to its key changed, or that the
  key is no longer given, is a new row of the key's input log, one `Rewritten` per route the key had or has, with
  the event `before` and `after` (`None` where the key was not given it on that route before, or is no longer),
  the source's state now (`None` for an event that is gone) and the row's position, after every input the key
  was given before. <!-- test: tests/history/rewrites/revisions.rs::a_changed_input_is_a_new_row_of_its_key_whose_routes_share_its_position --> <!-- test: tests/platform/host/rewrites.rs::a_projection_is_given_no_state_for_an_event_a_rewrite_removes --> An event a rewrite newly gives a key is an ordinary input there, handed to `project`. <!-- test: tests/history/rewrites/revisions.rs::an_event_newly_given_to_a_key_is_an_ordinary_input_there -->
  `writes.replace(St, events)` replaces what the projection appended to a stream for that input (upstream's
  `reviseEntries`, Platform.ts): entries keep their seq, extra ones go, extra events are appended. <!-- test: tests/history/rewrites/rewriting.rs::a_projection_replaces_the_entries_it_appended_and_they_keep_their_seq -->
  `writes.append(St, event)` appends after every entry the key has, as upstream admits it (InMemory.ts
  `admitStreamWrite`: the row is after the key's last). <!-- test: tests/history/rewrites/stream_writes.rs::a_rewrite_handler_appends_after_every_entry --> Policies and sagas are not told: what they did has
  happened. <!-- test: tests/history/rewrites/books.rs::a_policy_is_not_told_of_a_rewrite_of_the_event_it_reacted_to --> <!-- test: tests/platform/host/sagas.rs::a_waiting_saga_run_is_neither_restarted_nor_told_when_the_event_that_started_it_is_rewritten -->
- A rewrite reaches each projection given a variant it `CHANGES` (a projection's `ON`), from its aggregate or from
  a view built from it, whose state rides on every event the view emits, so a view reached reaches whatever it
  feeds (upstream's `rewriteReach`). <!-- test: src/dynamic/binding/tests/checks.rs::a_rewrite_reaches_a_projection_by_the_tags_it_changes_and_the_projection_takes --> <!-- test: src/dynamic/binding/tests/checks.rs::a_rewrite_reaches_a_projection_through_a_view_that_passes_on_what_it_takes --> <!-- test: tests/platform/host/rewrites.rs::a_rewrite_changes_the_events_the_state_every_view_and_every_projection --> A delete changes every variant. <!-- test: tests/history/rewrites/changes.rs::a_delete_reaches_a_projection_of_a_variant_its_changes_do_not_name --> Each run of the model
  builds its handlers first, and a projection a rewrite reaches that does not follow it (no `Rewrites<S>` for that
  source) refuses the model then, with every such pair (upstream's `MissingRewriteHandler`, as its Layer is
  built): a story fails with that `DefinitionError` before its first step, and `HostBuilder::build` answers
  `HostError::Refused`. <!-- test: tests/history/rewrites/rewriting.rs::a_projection_a_rewrite_reaches_without_a_rewrite_handler_refuses_the_story --> A rewrite that does nothing is still written down. <!-- test: tests/history/rewrites/changes.rs::a_delete_reaches_a_projection_of_a_variant_its_changes_do_not_name -->
- A run is named by an id; a run with an id the instance has seen changes nothing and returns its receipt
  (`RewriteReceipt { stream, rewrite_id, changed }`). <!-- test: tests/platform/host/rewrites.rs::a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time --> `RewriteOptions` (upstream's `Rewrite.Options`) is the
  one set of options of every caller: `RewriteOptions::id("forget-1")` names the run, and without one the caller
  names it (`story:<step>` in a story, the next id of the step in a policy or saga, `host:<n>` on a host). <!-- test: tests/platform/host/rewrites.rs::a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time --> <!-- test: tests/platform/host/rewrites.rs::without_an_id_the_host_names_each_rewrite_run_itself --> <!-- test: tests/platform/telemetry/revisions.rs::a_rewrite_is_a_client_span_naming_its_run --> <!-- test: tests/history/rewrites/ids.rs::a_rewrite_from_a_policy_or_a_saga_is_named_by_the_next_id_of_its_step -->
  A story's `rewrite_with`, `cx.rewrite_with` and a host's `rewrite_with` take it.
- `quietly()` before a story's `rewrite` or `compact` (upstream's `quietly`): the `then`s after it see nothing of
  it, neither the events it replaced nor the roll-up. <!-- test: tests/history/rewrites/compacting.rs::a_then_after_a_quiet_rewrite_or_compaction_sees_nothing_of_it --> It is a story's alone: a host has no `then`s.
- A compaction's `after_events` (upstream's `after: { events }`, an option of its implementation, `Compacts<C>`):
  past that many events since it last compacted, an instance compacts by itself after its own commit. <!-- test: tests/platform/host/compactions.rs::an_instance_compacts_by_itself_once_it_holds_more_events_than_its_compaction_allows --> A lossy
  roll-up there changes nothing; a failing `archive` is one of the run's failures (the commit stands). <!-- test: tests/platform/host/compactions.rs::an_instance_past_its_compactions_after_events_keeps_its_events_when_the_roll_up_would_lose_state --> <!-- test: tests/platform/host/compactions.rs::a_failing_archive_of_an_instance_compacting_by_itself_is_a_failure_of_the_run_and_the_commit_stands -->
- `rewritten(receipt)` (upstream's `client.rewritten`, on a host): upstream waits until every consumer took the
  rewrite. Here the views and projections take it before the rewrite returns, so it answers at once: `Ok`, or
  `NeverRan` (no run under that id on the instance) or `Untaken` (a projection failed taking it, with the
  failures). <!-- test: tests/platform/host/rewrites.rs::a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time --> <!-- test: tests/platform/host/rewrites.rs::rewritten_names_a_run_that_never_ran --> <!-- test: tests/platform/host/rewrites.rs::rewritten_answers_untaken_with_the_failures_when_a_projection_fails_taking_the_rewrite -->
- A compaction commits its roll-up, hands what it replaces to its implementation's `archive` (an `Err` is a
  defect, and the compaction changes nothing), then removes it. <!-- test: tests/platform/host/compactions.rs::a_compaction_replaces_the_history_with_its_roll_up_and_hands_over_what_it_removes --> <!-- test: tests/history/rewrites/compacting.rs::a_compaction_whose_archive_fails_fails_the_story_and_removes_nothing --> The roll-up is the declaration's (`Compaction::rollup`, upstream's `rollup`); where
  the events go and when an instance compacts by itself are the implementation's (`Compacts<C>`, upstream's
  `toLayer` and its options), which each run builds with the factory `.compaction(C, make)` was given.
  Folding the roll-up from the initial state and from the current one must give the state back, or it is
  refused with `CompactionLossy`. <!-- test: tests/history/rewrites/compacting.rs::a_compaction_that_would_lose_state_fails_the_story --> Views and projections receive the roll-up like any other event, except a
  view key that already folded the events it replaces, which keeps what it built. <!-- test: tests/history/rewrites/compacting.rs::a_compaction_rolls_the_history_up_and_views_keep_what_they_built --> Policies never receive it. <!-- test: tests/history/rewrites/compacting.rs::a_policy_that_reacts_to_every_event_is_never_told_of_a_compactions_roll_up -->
- From a policy or a saga: `cx.rewrite(&instance, rewrite).await` and `cx.compact(&instance, C).await` (the run's
  own implementation of `C` archives). <!-- test: tests/history/rewrites/rewriting.rs::a_saga_rewrites_and_every_view_has_followed_when_the_step_returns --> <!-- test: tests/history/rewrites/books.rs::a_policy_that_compacts_a_closed_book_commits_its_roll_up_and_the_runs_own_archive_keeps_what_it_replaces -->
  In a story, a `then` after a `rewrite` or `compact` step sees what commits after it, and what was new
  before it; the roll-up is new. <!-- test: tests/history/rewrites/rewriting.rs::an_event_no_then_saw_before_a_rewrite_step_is_still_new_after_it --> <!-- test: tests/history/rewrites/rewriting.rs::a_rewrite_and_a_compaction_are_steps -->


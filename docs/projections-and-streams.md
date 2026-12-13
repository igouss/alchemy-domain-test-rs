Up: [README.md](../README.md)

## Projections and streams

A projection consumes events into a store it owns: a table, an index, or a stream. It holds its store (as a
policy holds its ports), declares its sources and the streams it writes with its derive, and implements
`Projects<S>` per source:

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::aggregate::Ref;
# use alchemy_domain_test::message::Variants;
# use alchemy_domain_test::view::To;
# use alchemy_domain_test::projection::{Projection, Projects, Rewrites};
# use alchemy_domain_test::projection::Rewritten;
# use bank_domain::{Account, AccountCard, AccountCards, AccountEvent, AccountSummary, Cents, CurrentActor};
# use bank_domain::{LedgerRow, LedgerStore, MovementKind, Transfer, TransferEvent};
# use std::rc::Rc;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use alchemy_domain_test::stream::StreamWrites;

#[derive(Debug, Projection)]
#[projection(sources(Account, Transfer), rewrites(Account))]   // rewrites: see "Rewrites and compactions"
pub struct Ledger { store: Rc<LedgerStore> }

impl Projects<Transfer> for Ledger {
    const ON: Variants<TransferEvent> = variants![TransferEvent::Requested];   // upstream's `on`
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::Requested { from, to, .. } => {
                vec![To::route("out", from.clone()), To::route("in", to.clone())]   // a transfer lands on both accounts
            }
            _ => Vec::new(),
        }
    }
    fn project(&self, input: &Fold<'_, Transfer>, _: &mut StreamWrites) -> Result<(), Defect> {
        if let TransferEvent::Requested { amount, .. } = input.event {
            let route = input.route.unwrap_or_default();
            let kind = if route == "out" { MovementKind::TransferOut } else { MovementKind::TransferIn };
            let id = format!("{}:{}:{route}", input.envelope.stream, input.envelope.seq);
            self.store.upsert(LedgerRow { id, account: input.key.into(), kind, amount: *amount });
        }
        Ok(())
    }
}
# impl Projects<Account> for Ledger {
#     const ON: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited];
#     fn project(&self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
#         Ok(())
#     }
# }
# impl Rewrites<Account> for Ledger {
#     fn rewrite(&self, _: &Rewritten<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
#         Ok(())
#     }
# }

let bank = Model::builder("Bank")
#   .aggregate(Account)
#   .aggregate(Transfer)
#   .view(AccountSummary)
    .projection(|r| Ledger { store: r.shared() })   // each run its own Rc<LedgerStore>
    .projection(|_| AccountCards)                    // #[projection(sources(Emitted<AccountSummary>), writes(AccountCard))]
    .stream(AccountCard)                             // its owner and agents read it: "Who reads a view" in views.md
    .build()?;
# let requested = TransferEvent::Requested {
#     from: "a-1".into(),
#     to: "a-2".into(),
#     amount: Cents::new(20),
#     requested_by: CurrentActor::Customer("sam".into()),
#     needs_approval: false,
# };
# Story::new()
#     .given(&Transfer::at("t-1"), [requested])
#     .resource::<LedgerStore>(|ledger| {
#         let rows = ledger.rows();
#         let kinds: Vec<_> = rows.iter().map(|row| (row.account.to_string(), row.kind)).collect();
#         kinds == [("a-2".to_string(), MovementKind::TransferIn), ("a-1".to_string(), MovementKind::TransferOut)]
#     })
#     .check_on(&InMemory::new(bank));
# Ok(())
# }
```

- `ON` names the variants of the source's events it consumes (every one, unless said otherwise); `variants!`
  takes each by its path (`AccountEvent::Opened`, `crate::events::AccountEvent::Opened`) and checks, as it
  compiles, that each is a variant of one event enum whose `#[derive(Message)]` lists it (its `Message::VARIANTS`):
  a hand-written `tag` cannot drift from the variants named. The projection is given the events of those
  variants by their tags, a variant's name or the tag `#[message(tag = "..")]` gives it. <!-- test: tests/stories/tags.rs::a_projection_and_a_rewrite_reach_the_variants_they_name_by_their_tags --> <!-- test: tests/history/rewrites/revisions.rs::a_changed_input_is_a_new_row_of_its_key_whose_routes_share_its_position --> A rewrite reaches the projection only through them (see
  "Rewrites and compactions"). <!-- test: src/dynamic/binding/tests/checks.rs::a_rewrite_reaches_a_projection_by_the_tags_it_changes_and_the_projection_takes --> <!-- test: tests/history/rewrites/rewriting.rs::a_projection_given_none_of_the_variants_a_rewrite_changes_need_not_follow_it -->
- A handler gets each input as a `Fold`, as a view's does: the key and route it was routed to, the source, the
  event, the source's state (a view's, or `()`), the event's `Envelope` (for a view's event: `View/key`, its emission's number, and the command
  that caused it) and its `position` in the key's input log (routes to one key share it). <!-- test: tests/history/rewrites/revisions.rs::a_changed_input_is_a_new_row_of_its_key_whose_routes_share_its_position --> <!-- test: tests/bank/projections.rs::a_projection_over_a_view_gets_its_events_and_state --> <!-- test: tests/bank/projections.rs::a_views_event_carries_its_number_among_its_keys_emissions -->
- Inputs are handled one at a time, in order per key, as the event commits: a projection is a read, like a view
  fold, and orders nothing. <!-- test: tests/bank/projections.rs::streamed_reads_from_where_the_last_step_left_off --> <!-- test: tests/runs/conflicts.rs::a_projection_whose_inputs_meet_on_one_key_adds_no_order --> History (`given`) reaches projections. <!-- test: tests/bank/projections.rs::history_reaches_projections --> An `Err` from `project` is a defect, and the
  story fails with `a policy or projection failed: projection Ledger ← .. died: ..`. <!-- test: tests/bank/projection_failures.rs::a_failing_projection_fails_the_story -->
- A stream is a keyed, append-only log. `writes.append(AccountCard, event)` appends to the input's key, and
  `writes.replace(AccountCard, events)` replaces what was appended to it for the input (see "Rewrites and
  compactions"); either handler may do either, applied in the order written, as upstream's `Stream.append` and
  `Stream.rewrite` may be called in either (Model.ts `streamHost`). <!-- test: tests/history/rewrites/stream_writes.rs::a_write_handler_replaces_what_it_appended_for_its_input --> <!-- test: tests/history/rewrites/stream_writes.rs::a_rewrite_handler_appends_after_every_entry --> <!-- test: tests/bank/projections.rs::appends_to_a_stream_once_per_input --> Only the stream's one writer may write (a
  stream with two writers is a `DefinitionError`, as is a stream not in the model). <!-- test: tests/bank/projection_failures.rs::refuses_a_model_whose_projections_and_streams_are_not_well_defined --> Read it with the `streamed` steps, `World::entries(St, key)` in a rule, or `Effects::entries`.
- Upstream runs a projection at least once per input: make its writes idempotent. A story hands each input over
  once. <!-- test: tests/bank/projections.rs::appends_to_a_stream_once_per_input -->
- A model holds factories, not handlers. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> Each run of it (each order of concurrent work a story explores, each
  sequence `Verify` runs) builds its policies, projections, queries, sagas and compactions afresh, over one new
  `Resources` per run, as upstream builds a story's Layer per order: no run sees what another wrote. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> <!-- test: tests/runs/fresh_runs.rs::each_sequence_verify_runs_writes_a_store_of_its_own --> A store
  its projection writes and its queries read is `r.shared::<LedgerStore>()` in each one's factory
  (`projection(make)`, `policy(make)`, `query(Q, make)`, `paged_query(Q, make)`, `saga(S, make)`,
  `compaction(C, make)`). <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> A handler that shares nothing ignores them (`.projection(|_| AccountCards)`), and
  each run builds a new one the same way. <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it --> Registering never builds one: `sources` is a function of the type. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it --> A story checks the run's store with
  `.resource::<LedgerStore>(|ledger| ..)`, which fails the step when no handler shares one or the check fails. <!-- test: tests/runs/fresh_runs.rs::a_resource_no_handler_shares_fails_the_step --> <!-- test: tests/runs/fresh_runs.rs::a_resource_that_fails_its_check_fails_the_step -->


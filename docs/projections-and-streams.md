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


A projection is a read, like a view's fold: it is given its inputs in order per key, one at a time (or a batch at a
time, below), as each event commits, history included, and it orders nothing, so it adds no order a story explores. <!-- test: tests/bank/projections.rs::history_reaches_projections --> <!-- test: tests/runs/conflicts.rs::a_projection_whose_inputs_meet_on_one_key_adds_no_order -->
An `Err` from a handler is a defect, and fails the story. <!-- test: tests/bank/projection_failures.rs::a_failing_projection_fails_the_story -->
`ON` names the variants it is given, by their tags, and a rewrite reaches it only through them (see
[Rewrites and compactions](rewrites-and-compactions.md)). <!-- test: tests/stories/tags.rs::a_projection_and_a_rewrite_reach_the_variants_they_name_by_their_tags --> <!-- test: tests/history/rewrites/rewriting.rs::a_projection_given_none_of_the_variants_a_rewrite_changes_need_not_follow_it -->
Upstream runs a projection at least once per input, so make its writes idempotent; a story hands each input over
once. <!-- test: tests/bank/projections.rs::appends_to_a_stream_once_per_input -->

A stream is a keyed, append-only log with one writer: a projection appends to its input's key, or replaces what
it appended for that input, in either handler, as upstream's `Stream.append` and `Stream.rewrite` may be called
in either. <!-- test: tests/history/rewrites/stream_writes.rs::a_write_handler_replaces_what_it_appended_for_its_input --> <!-- test: tests/history/rewrites/stream_writes.rs::a_rewrite_handler_appends_after_every_entry --> A stream with two writers, or not in the model, is a `DefinitionError`. <!-- test: tests/bank/projection_failures.rs::refuses_a_model_whose_projections_and_streams_are_not_well_defined -->

### Batches

A projection declared `batches` and registered with `projection_in_batches(size, make)` is handed up to `size`
inputs of one key at once, as upstream's `batch`: each input to `project` or `rewrite`, then `Batches::flush`
once per run of one kind, a batch that mixes a rewrite's revisions with new inputs being split into runs as
upstream's `projectionRuns` splits it. <!-- test: tests/runs/batches.rs::a_commands_events_are_one_batch_split_by_its_size --> <!-- test: tests/runs/batches.rs::a_rewrite_hands_its_rows_over_a_run_of_one_kind_at_a_time --> <!-- test: tests/runs/batches.rs::inputs_of_two_sources_keep_their_order_in_one_batch -->
A batch holds what one step gave a key (a command's events, a `given`'s, a rewrite's): a story hands every batch
over as its step ends, a host and `Verify` as the deliveries of each commit end, and a stream read, a query, a rewrite, a compaction and a clock
move hand over what is held first, so they see it written. Upstream's `wait`, which holds a batch open for later
commands, is [planned](not-ported-planned.md). <!-- test: tests/runs/batches.rs::nothing_is_held_past_the_step_that_gave_it --> <!-- test: tests/runs/batches.rs::a_host_never_holds_a_batch --> <!-- test: tests/runs/batches.rs::a_policy_that_reads_a_stream_reads_what_is_held_written --> <!-- test: tests/runs/batches.rs::a_rewrite_hands_over_what_is_held_first -->
An `Err` from `flush` fails the batch's run, as `projection Tallies [t-1] ← flush (2 inputs) died: ..`, none of
the run's stream writes land, and the projection is built afresh from its factory. <!-- test: tests/runs/batches.rs::a_failing_flush_fails_the_story --> <!-- test: tests/runs/batches.rs::a_run_that_failed_writes_none_of_its_stream_entries --> <!-- test: tests/runs/batches.rs::a_projection_whose_batch_failed_is_built_afresh -->

### A store per run

A model holds factories, not handlers. Each run of it (each order of concurrent work a story explores, each
sequence `Verify` runs) builds its policies, projections, queries, sagas and compactions afresh, over a new
`Resources`, as upstream builds a story's Layer per order: no run sees what another wrote. <!-- test: tests/runs/fresh_runs.rs::each_order_a_story_explores_writes_a_store_of_its_own --> <!-- test: tests/runs/fresh_runs.rs::each_sequence_verify_runs_writes_a_store_of_its_own -->
A store a projection writes and a query reads is `r.shared::<LedgerStore>()` in each one's factory, and a story
checks the run's store with `.resource::<LedgerStore>(|ledger| ..)`. <!-- test: tests/runs/fresh_runs.rs::a_resource_that_fails_its_check_fails_the_step --> Registering builds nothing: what a block
reads and writes is a function of its type. <!-- test: tests/runs/fresh_runs.rs::a_policy_is_built_afresh_for_each_run_and_never_to_declare_it -->

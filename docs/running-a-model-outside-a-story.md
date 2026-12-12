Up: [README.md](../README.md)

## Running a model outside a story

A `Host` (module `host`) runs a model outside a story, driven by its embedder: a server, a REPL, a test that
is not a story. It is upstream's `InMemory` platform with its `Control`, on the runtime a story runs on and
through the same operations its steps use (a send, a schedule, a rewrite are one code path for both).

```rust
# use alchemy_domain_test::host::{Caller, Due, Host, SendOptions, block_on};
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::query::PageOptions;
# use alchemy_domain_test::rewrite::RewriteOptions;
# use alchemy_domain_test::telemetry::Recorder;
# use bank_domain::*;
# use std::time::Duration;
# async fn fraud_api(_: Score) -> Result<Scored, ScoringUnavailable> {
#     Ok(Scored { risk: 0.1 })
# }
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let recorder = Recorder::new();
# let an_hour = Duration::from_secs(3600);
# let sams = || ForAccount { account: "a-1".into() };
let host = Host::builder(bank()?)
    .adapter::<Score, _, _>(|score| async move { fraud_api(score).await })   // each external operation
    .provide(CurrentActor::System("bank".into()))                           // what every call is given
    .tracer(recorder.clone())                                               // or meter, telemetry, continuing
    .trace_views(false)                                                     // upstream's telemetry { views }: no fold spans
    .start(Timestamp::parse("2026-01-01T00:00:00Z").expect("a time"))      // the clock's start (this, by default)
    .build()?;                                                              // the handlers' factories run here
# for (id, owner) in [("a-1", "sam"), ("a-2", "kim")] {
#     let open = OpenAccount { account_id: id.into(), owner: owner.into(), tax_id: Redacted::new(format!("tax-{owner}").into()) };
#     let by = Caller::new().provide(CurrentActor::Customer(owner.into()));
#     host.send_with(open, SendOptions::id(format!("open-{id}")).by(by))?;
# }
let account = Account::at("a-1");

let deposit = DepositMoney { account_id: "a-1".into(), amount: Cents::new(500) };
let receipt = host.send_with(deposit, SendOptions::id("d-1"))?;              // Receipt { reply, commits, events }
let freeze = FreezeAccount { account_id: "a-1".into(), reason: "kyc".into() };
let due = host.schedule(freeze, Due::after(an_hour).id("freeze-1"))?;        // ScheduleReceipt { command_id, at }
host.unschedule(&account, "freeze-1")?;                                       // UnscheduleError names what it was
block_on(host.settle())?;                                                     // policies, sagas, due commands run
let (state, version, events) = (host.state(&account)?, host.version(&account)?, host.events(&account)?);  // StoredEvent { seq, event }, with gaps
let (summary, cards) = (host.view(AccountSummary, "a-1")?, host.entries(AccountCard, "a-1")?);
let caller = Caller::new().provide(CurrentActor::Customer("sam".into()));
host.view_as(AccountSummary, "a-1", &caller)?;                                // a client's read, judged: QueryError::Rejected
host.peek_as(AccountCard, "a-1", &caller)?;
host.entries_as(AccountCard, "a-1", &caller)?;
host.query(AccountTotal, sams())?;
host.query_page(AccountMovements, sams(), &PageOptions::new().take(10))?;
let forget = ForgetOwner { customer_id: "sam".into() };
let rewritten = host.rewrite_with(&account, forget, RewriteOptions::id("forget-1"), &Caller::new())?;
host.rewritten(&rewritten)?;
host.compact(&account, BringForward)?;
let input = TransferInput {
    from: "a-1".into(),
    to: "a-2".into(),
    amount: Cents::new(200),
    requested_by: CurrentActor::Customer("sam".into()),
    needs_approval: true,
};
host.start(ExecuteTransfer, "t-1", input)?;                                   // SagaExecution { saga, key }
host.signal(ExecuteTransfer, "t-1", Approval, ApprovalOutcome::Approved)?;
block_on(host.settle())?;
block_on(host.result(ExecuteTransfer, "t-1"))?;                               // waits for the run to end
host.close()?;                                                                // releases what the handlers hold
# assert_eq!(receipt.reply, Balance { balance: Int::new(500) });
# assert_eq!(due.command_id, "freeze-1");
# assert_eq!((state.balance(), version, events.len()), (Int::new(500), 2, 2));
# assert_eq!(summary.map(|summary| summary.balance), Some(Int::new(500)));
# assert_eq!(cards.len(), 1);
# Ok(())
# }
```

- **Commands.** `send` and `send_with(command, SendOptions)` take an aggregate's command or a decision's and
  answer its `Receipt` or a `SendError`: `Rejected` (the command's rejection), `CommandIdReused`,
  `NotInModel` (nothing in the model decides it), `Defect` (it died: it was sent without a context it declares, say,
  or what it records would break an invariant the host enforces) or `Faulted`. <!-- test: tests/platform/host/commands.rs::a_rejected_command_is_not_kept_under_its_id --> <!-- test: tests/platform/host/commands.rs::another_command_under_a_used_id_is_refused_and_not_applied --> <!-- test: tests/platform/dynamic/hosts.rs::a_name_the_model_does_not_have_is_not_in_it --> <!-- test: tests/platform/host/commands.rs::a_command_sent_without_its_context_answers_a_defect --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_send_that_would_break_one_is_a_defect_and_commits_nothing --> <!-- test: tests/platform/dynamic/hosts.rs::a_host_callbacks_fault_halts_the_host_and_every_later_operation_answers_it --> `SendOptions::id` names the command; without
  one the host derives `host:1`, `host:2`, ... <!-- test: tests/platform/host/commands.rs::an_id_the_host_derived_is_refused_to_another_command --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_scheduled_command_dies_with_the_defect --> (upstream draws a random one), told apart by its command as a
  named one is, so another command sent under a derived id is refused. <!-- test: tests/platform/host/commands.rs::an_id_the_host_derived_is_refused_to_another_command --> Under an id an instance has
  accepted, a resend answers its first receipt with the events as they are now (a rewrite since changed or
  removed some), and a different command (another fingerprint) is `CommandIdReused`. <!-- test: tests/platform/host/commands.rs::a_command_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now --> <!-- test: tests/platform/host/commands.rs::another_command_under_a_used_id_is_refused_and_not_applied --> A rejection is not kept,
  and a deleted instance forgets what it accepted. <!-- test: tests/platform/host/commands.rs::a_rejected_command_is_not_kept_under_its_id --> <!-- test: tests/platform/host/commands.rs::a_deleted_instance_forgets_the_commands_it_accepted --> A decision keeps no fingerprint, as upstream's: anything sent
  under its id answers the first receipt. <!-- test: tests/platform/host/decisions.rs::a_decision_is_not_kept_when_rejected_and_answers_its_first_receipt_under_its_id -->
- **Callers.** A `Caller` provides services over the host's own (`Caller::new().provide(CurrentActor::..)`, as a
  command's middleware would) and the span the call is made in (`within(span)`). <!-- test: tests/platform/host/commands.rs::a_caller_provides_its_services_over_the_hosts --> <!-- test: tests/platform/telemetry/flows.rs::a_command_sent_by_a_caller_continues_the_span_it_is_made_in --> `send_with` takes one in its
  options (`SendOptions::id(..).by(caller)`); `schedule_with`, `unschedule_with`, `query_with`,
  `rewrite_with` and `compact_with` take one as their last argument, and `start_within` the span alone: a saga
  run is given none of a caller's services, nor the host's. <!-- test: tests/runs/provided_services.rs::a_saga_run_is_given_none_of_the_services_of_the_host_that_starts_it --> <!-- test: tests/platform/telemetry/sagas.rs::a_saga_run_a_host_starts_within_a_span_links_to_it --> A command, a query or a read
  made without a request context it declares, from the host or its caller, is a defect naming it
  (`WithdrawMoney needs the request context CurrentActor, and was sent without it`). It is checked as the call
  runs, not as it compiles, as a story's is: a caller's services are laid over those the host provides
  (`HostBuilder::provide`), so a caller's type cannot say what the call carries. <!-- test: tests/platform/host/commands.rs::a_command_sent_without_its_context_dies --> <!-- test: tests/platform/host/reads.rs::a_view_is_read_as_its_validator_judges_the_caller -->
- **Time.** A host has one clock, which only its embedder moves: `now()`, `set_clock(at)` (`ClockMovedBack` for
  an earlier time), `advance(by)`, and `next_wake()`, when the next scheduled command or saga timer is due. <!-- test: tests/platform/host/schedules.rs::the_clock_only_moves_forward -->
  Moving the clock runs nothing by itself: what fell due runs on the next `settle`. <!-- test: tests/platform/host/schedules.rs::a_timer_fires_once_the_clock_reaches_it_and_not_before --> An embedder on a real clock
  sleeps until `next_wake()`, sets the clock and settles.
- **Settling.** Nothing a command causes runs until `settle().await`: the policies, saga steps and due commands
  that are ready run in the order they were queued, and the adapters' calls are awaited, until nothing is left
  to run (upstream's `drain`; `idle` is the same here). <!-- test: tests/platform/host/settling.rs::the_policies_that_are_ready_run_in_the_order_they_were_queued --> <!-- test: tests/platform/dynamic/hosts.rs::a_command_by_value_is_decided_its_policy_runs_on_settle_and_everything_reads_by_name --> `SettleError`: `Faulted` (a host callback's fault halts the
  host, and every later operation that runs model code answers it), `DidNotSettle` (the model kept itself busy
  past the runtime's bound) or `Reentered` (an adapter settled the host from inside a settle). <!-- test: tests/platform/dynamic/hosts.rs::a_host_callbacks_fault_halts_the_host_and_every_later_operation_answers_it --> <!-- test: tests/platform/host/settling.rs::a_model_that_keeps_itself_busy_does_not_settle --> <!-- test: tests/platform/host/settling.rs::an_adapter_that_settles_the_host_from_inside_a_settle_is_refused --> `block_on` runs a
  future on the calling thread for an embedder with no executor. <!-- test: tests/platform/host/sagas.rs::starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result --> `result::<S>(key)` waits for a run to end: it
  ends as the host settles, so await it beside `settle` (or after it). <!-- test: tests/platform/host/sagas.rs::starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result --> <!-- test: tests/platform/host/control.rs::a_saga_run_whose_call_dies_is_one_of_the_deaths -->
- **What happened.** `failures()` (a policy, a projection or a compaction that failed), `deaths()` (saga runs that
  died, with their defect) and `commits()` (every stream and seq committed, in order) read upstream's `Control`. <!-- test: tests/platform/host/control.rs::a_policy_whose_call_dies_is_one_of_the_failures_and_the_command_stands --> <!-- test: tests/platform/host/control.rs::a_saga_run_whose_call_dies_is_one_of_the_deaths --> <!-- test: tests/platform/host/control.rs::every_commit_is_read_in_order -->
- **Stubs.** A host has no story to answer a stub: each external operation the model calls needs an adapter,
  and a call to one without dies with a defect. <!-- test: tests/platform/host/control.rs::a_call_to_an_operation_the_host_has_no_adapter_for_dies -->
- **Rewrites** are as in "Rewrites and compactions", with `rewritten(receipt)` for upstream's `client.rewritten`.
- **Run-time models.** `Host`'s by-name methods (`send_val`, `schedule_val`, `unschedule_on`, `state_on`,
  `version_on`, `events_on`, `view_on`, `entries_on`, `view_as_on`, `peek_as_on`, `entries_as_on`, `query_on`, `rewrite_on`, `compact_on`, `start_on`,
  `status_on`, `result_on`, `signal_on`, `interrupt_on`) and `HostBuilder`'s (`adapt_operation`, `provide_named`)
  are the same host by name and `Val` for a model defined at run time: a name the model lacks is `NotInModel`. <!-- test: tests/platform/dynamic/hosts.rs::a_name_the_model_does_not_have_is_not_in_it --> The wasm binding's `createHost` is this host for a JavaScript model (see
  [`wasm/README.md`](../wasm/README.md)).
- **What is not ported.** The Durable Objects platform; InMemory's real-clock mode (its timers fire on the
  wall clock; a host's fire when its embedder settles after moving the clock); reads with `atLeast` and
  `waitFor` (after a settle every view and projection is caught up); calls from several threads (a host is
  single-threaded, as the runtime is); the data stored the old way that Rewrite.test.ts migrates.


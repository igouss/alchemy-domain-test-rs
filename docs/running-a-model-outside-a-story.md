Up: [README.md](../README.md)

## Running a model outside a story

A `Host` (module `host`) runs a model outside a story, driven by its embedder: a server, a REPL, a test that
is not a story. It is upstream's `InMemory` platform with its `Control`, on the runtime a story runs on and
through the same operations its steps use (a send, a schedule, a rewrite are one code path for both).

```rust
let host = Host::builder(bank()?)
    .adapter::<Score, _, _>(|score| async move { fraud_api(score).await })   // each external operation
    .provide(CurrentActor::System("bank"))                                  // what every call is given
    .tracer(tracer)                                                         // or meter, telemetry, continuing
    .trace_views(false)                                                     // upstream's telemetry { views }: no fold spans
    .start(Timestamp::parse("2026-01-01T00:00:00Z").unwrap())               // the clock's start (this, by default)
    .build()?;                                                              // the handlers' factories run here

let receipt = host.send_with(deposit, SendOptions::id("d-1"))?;              // Receipt { reply, commits, events }
let due = host.schedule(ExpireHold { .. }, Due::after(an_hour).id("x"))?;  // ScheduleReceipt { command_id, at }
host.unschedule(&Hold::at("h-1"), "x")?;                                    // UnscheduleError names what it was
block_on(host.settle())?;                                                   // policies, sagas, due commands run
host.state(&account); host.version(&account); host.events(&account);        // StoredEvent { seq, event }, with gaps
host.view(AccountSummary, "a-1"); host.entries(AccountCard, "a-1");
host.view_as(AccountSummary, "a-1", &caller)?;                              // a client's read, judged: QueryError::Rejected
host.peek_as(AccountCard, "a-1", &caller)?; host.entries_as(AccountCard, "a-1", &caller)?;
host.query(AccountTotal, input)?; host.query_page(AccountMovements, input, &PageOptions::new().take(10))?;
let rewritten = host.rewrite_with(&account, forget, RewriteOptions::id("forget-1"), &Caller::new())?;
host.rewritten(&rewritten)?;
host.compact(&account, BringForward)?;
host.start(ExecuteTransfer, "t-1", input)?;                               // SagaExecution { saga, key }
host.signal(ExecuteTransfer, "t-1", Approval, true)?;
block_on(host.result(ExecuteTransfer, "t-1"));                           // waits for the run to end
host.close()?;                                                              // releases what the handlers hold
```

- **Commands.** `send` and `send_with(command, SendOptions)` take an aggregate's command or a decision's and
  answer its `Receipt` or a `SendError`: `Rejected` (the command's rejection), `CommandIdReused`, `Defect`
  (nothing in the model decides it, or a handler died) or `Faulted`. `SendOptions::id` names the command; without
  one the host derives `host:1`, `host:2`, ... (upstream draws a random one), told apart by its command as a
  named one is, so another command sent under a derived id is refused. Under an id an instance has
  accepted, a resend answers its first receipt with the events as they are now (a rewrite since changed or
  removed some), and a different command (another fingerprint) is `CommandIdReused`. A rejection is not kept,
  and a deleted instance forgets what it accepted. A decision keeps no fingerprint, as upstream's: anything sent
  under its id answers the first receipt.
- **Callers.** A `Caller` provides services over the host's own (`Caller::new().provide(CurrentActor::..)`, as a
  command's middleware would) and the span the call is made in (`within(span)`). `send_with` takes one in its
  options (`SendOptions::id(..).by(caller)`); `schedule_with`, `unschedule_with`, `query_with`,
  `rewrite_with`, `compact_with` and `start_with` take one as their last argument. A command, a query or a read
  made without a request context it declares, from the host or its caller, is a defect naming it
  (`WithdrawMoney needs the request context CurrentActor, and was sent without it`).
- **Time.** A host has one clock, which only its embedder moves: `now()`, `set_clock(at)` (`ClockMovedBack` for
  an earlier time), `advance(by)`, and `next_wake()`, when the next scheduled command or saga timer is due.
  Moving the clock runs nothing by itself: what fell due runs on the next `settle`. An embedder on a real clock
  sleeps until `next_wake()`, sets the clock and settles.
- **Settling.** Nothing a command causes runs until `settle().await`: the policies, saga steps and due commands
  that are ready run in the order they were queued, and the adapters' calls are awaited, until nothing is left
  to run (upstream's `drain`; `idle` is the same here). `SettleError`: `Faulted` (a host callback's fault halts the
  host, and every later operation that runs model code answers it), `DidNotSettle` (the model kept itself busy
  past the runtime's bound) or `Reentered` (an adapter settled the host from inside a settle). `block_on` runs a
  future on the calling thread for an embedder with no executor. `result::<S>(key)` waits for a run to end: it
  ends as the host settles, so await it beside `settle` (or after it).
- **What happened.** `failures()` (a policy, a projection or a compaction that failed), `deaths()` (saga runs that
  died, with their defect) and `commits()` (every stream and seq committed, in order) read upstream's `Control`.
- **Stubs.** A host has no story to answer a stub: each external operation the model calls needs an adapter,
  and a call to one without dies with a defect.
- **Rewrites** are as in "Rewrites and compactions", with `rewritten(receipt)` for upstream's `client.rewritten`.
- **Run-time models.** `Host`'s by-name methods (`send_val`, `schedule_val`, `unschedule_on`, `state_on`,
  `version_on`, `events_on`, `view_on`, `entries_on`, `view_as_on`, `peek_as_on`, `entries_as_on`, `query_on`, `rewrite_on`, `compact_on`, `start_on`,
  `status_on`, `result_on`, `signal_on`, `interrupt_on`) and `HostBuilder`'s (`adapt_operation`, `provide_named`)
  are the same host by name and `Val` for a model defined at run time: a name the model lacks is `NotInModel`. The wasm binding's `createHost` is this host for a JavaScript model (see
  [`wasm/README.md`](../wasm/README.md)).
- **What is not ported.** The Durable Objects platform; InMemory's real-clock mode (its timers fire on the
  wall clock; a host's fire when its embedder settles after moving the clock); reads with `atLeast` and
  `waitFor` (after a settle every view and projection is caught up); calls from several threads (a host is
  single-threaded, as the runtime is); the data stored the old way that Rewrite.test.ts migrates.


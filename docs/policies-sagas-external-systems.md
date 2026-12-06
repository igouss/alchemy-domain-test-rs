Up: [README.md](../README.md)

## Policies, sagas, external systems

```rust
impl Policy for FraudScreening {
    const NAME: &'static str = "FraudScreening";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

impl Reacts<Account> for FraudScreening {
    fn reacts_to(event: &AccountEvent) -> bool {
        matches!(event, AccountEvent::MoneyWithdrawn { amount, .. } if *amount >= 1000)
    }

    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        let AccountEvent::MoneyWithdrawn { amount, .. } = trigger.event else {
            return;
        };
        let account_id = Str::from(trigger.source.id());
        if let Ok(scored) = cx.call(Score { account_id: account_id.clone(), amount }).await
            && scored.risk > 80
        {
            let _ = cx.send(FlagAccount { account_id, risk: scored.risk }).await;
        }
    }
}
```

A policy is registered by type, `.policy::<FraudScreening>()`, when it implements `Default` (a unit struct
derives it), or by a factory that gets the run's `Resources`, `.policy_with(|r| Notifier { outbox: r.shared() })`:
each run builds its own (see "Projections and streams"), and declaring it builds none. A saga, a projection, a query and a compaction register the same way.

`Effects` sends commands, calls operations, starts sagas, schedules commands, reads state and views, and in a
saga sleeps and waits for signals (`wait_for::<Approval>(timeout)`). See `examples/bank` for a bank with views,
policies and a transfer saga with a compensation, and `tests/` for its stories.

`schedule(command, due).await` sends a command later: `due` is a `Timestamp`, a `Duration`, or a `Due` with an id of
the caller's (`Due::after(an_hour).id("expire:h-1")`). Scheduling under an id the instance already has replaces
that command, pending or already run, so a deadline can be armed again; without an id the command gets one
derived as a send's, and replaces nothing. The `ScheduleReceipt` has the id; `unschedule(&instance, id)` cancels
the command, or says why it could not (`AlreadyExecuted`, `AlreadyCancelled`, `NotScheduled`), as upstream's
aggregate client does. Only an aggregate's command is scheduled: a decision's ends the task with a defect
(`TransferMoney cannot be scheduled`), as upstream's decision client dies.

`start(key, input).await` returns the saga's `Run`, and `saga::<S>(key).await` gets one started or not (a saga the
model does not run ends the task with a defect): `status()`, `signal::<G>(value)`
(the run gets the value when it waits for `G`, or at once if it does), and `result().await`, which waits for the
run to end (a run that dies takes the waiting task with it), as upstream's `Saga.Run` (Saga.ts) does.
`interrupt()` stops a run where it waits (upstream's `run.interrupt`, its engine's `interrupt`): a run waiting on a
signal, a sleep, a call or another run's result stops there, and one between waits at its next; it ends
`SagaStatus::Interrupted`, which is no death, so a story need not assert it (a `SagaExpected::Died` does not match
it). A run that has not started, or has ended, is left as it is. What waits for an interrupted run's result is
interrupted with it: a saga run ends interrupted too, and a policy's reaction fails the story (`policy P ← E (S#n)
was interrupted`), as upstream's interrupted reaction is one of its failures. A typed saga is stopped at its
`.await` and dropped, as a Rust future is cancelled: it has no compensations to run (upstream's
`withCompensation` is an Effect finalizer, and a Rust saga undoes what it did in its own code, as on a
rejection). A model defined at run time is told instead (see "Models defined at run time"), so it can undo what
it did before it ends. Among how a run ends, a death outranks a rejection, which outranks an interruption
(upstream's `statusOf`): an interrupted run that still returns its output ends interrupted. `Host::interrupt::<S>(key)`
does the same from outside.

A policy lists its sources (aggregates, or views' emitted events) and implements `Reacts<S>` for each, as a view
implements `Folds<S>`. It runs in order per key: its source instance, unless `keys` says otherwise (upstream's
policy `key` and `keyOf`). `fn keys(trigger: &Trigger<Booking>) -> Vec<To>` sends a trigger to other keys, each
optionally through a named route (`To::route("guest", id)`); the policy runs once per key and route, with them on
the `Trigger` (`trigger.key`, `trigger.route`), and triggers for one key run one at a time, whatever instance
(or source) they come from. A `Trigger` carries its event's envelope too: `seq`, `at`, and the `command_id` and
`correlation_id` of the command that recorded it (or that the view key emitting it folded): a policy over a wallet's deposits and the payments that move money out of it and
into another (routes `out` and `in`) runs each wallet's triggers in turn.

`all`, `join` and `race` wait on several effects at once, as upstream's `Effect.all`, `forEach` with
`concurrency` and `raceAll` do: two stubbed calls made in an `all` are both pending, in order, for the story to
answer in any order; a branch that dies kills the task; a stubbed call a lost `race` was waiting on is withdrawn. A real call a
lost `race` was waiting on is dropped unfinished: it stays recorded with no end, so the story fails on it as
unasserted, and `returned` says it has not ended. A task waits on one signal at a time.

An adapter (`Story::adapter`) returns a `Result`; `Story::adapter_exit` returns an `Exit`, whose `Die(defect)`
kills the policy or saga run that made the call, as a defect in a real system would. A `Defect` is said in words
(upstream's `String(defect)`, which is how two compare) and may carry the value it died with
(`Defect::with_value(message, value)`, read back with `defect.value::<T>()`; `Defect::with_val` and `val()` at
run time): a died run's status (`SagaStatus::Died`, `Host::status`, `Host::deaths`) keeps it, and a task waiting
for the run's result dies with that same defect, as upstream's `Run.result` does.


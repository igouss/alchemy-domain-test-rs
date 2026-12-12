Up: [conformance/RESULTS.md](../../RESULTS.md)

## (d) Limits of the binding or the shim

None open.

### D5 (resolved). A policy could not provide services to the commands it sends

- **Tests (2), cloudflare-domain/Bank.story.test.ts:** "a risky withdrawal freezes the account (an external system call suspends until answered)" and "race: the account is closed while the fraud check is pending". Both pass.
- **Before:** upstream's `FraudReview` policy sends `FreezeAccount` inside `Effect.provideService(CurrentActor, system("FraudReview"))`; the binding's `fx.send` took no services, so `decide` died `Service not found: Bank/CurrentActor`.
- **Now:** the shim's aggregate and decision clients capture the request context where `send` or `schedule` runs, as upstream's `RequestContext.capture` does, and pass it with the command; a service the story provides goes as its `Provide` step passes it, any other encoded and restored for `decide` (`RequestContext.restore`). The binding (src/wasm/task/commands.rs `providing`) maps each key to its service slot and applies it with `Effects::with`, over the story's provided services. Smoke check: "provided services reach decide" in wasm/smoke/binding.mjs.

### D1 (resolved). A handler's requests were performed one at a time

- **Tests (4):** Saga.test.ts "waits for a signal before it runs" and "rejects when the wait times out on the story's clock" (`DurableDeferred.raceAll` of a signal against `DurableClock.sleep("24 hours")`); Story.test.ts "a policy waits on several calls at once" and "a saga runs two activities at once" (`Effect.forEach` with `concurrency: "unbounded"`). All four pass now.
- **Before:** the binding performed a handler's requests in order, each once the one before it settled, so the second call was not pending when the story checked it, and a race's losing wait held the task's queue.
- **Now, library:** `all`, `join` and `race` (src/concurrent.rs) poll their branches together, and when several branches of one task pause in one poll their notes merge (`Note::merge`, src/runtime/mod.rs: a death wins, then a yield, then a hold, then the earliest wake-up). A branch waiting on a real call keeps the task polled when that ends. A stubbed call a lost race was waiting on is withdrawn. Native tests: tests/stories/orders/calls.rs `a_policy_waits_on_several_calls_at_once`, `the_first_effect_to_end_wins_a_race`.
- **Now, binding** (src/wasm/task/turn.rs): a handler's requests are performed together, each polled once per poll of the task. After the handler last ran, the task holds its turn until the host is idle (a `setTimeout(0)` tick), then waits on its effects in flight; with nothing in flight it holds as before. The trace counts overlapping requests in each of the four (`overlappingRequests`: 1, 1, 1 and 3 for "waits for a signal before it runs").
- **Limit left:** a handler that asks for effects at once and then awaits its own timers or I/O (not `fx`) may park on the effects in flight before it asks for the next one (wasm/README). No test here does.

### D2, D3, D4 (resolved)

- **D2. Redacted values were printed in clear** (Story.test.ts "a report never prints a redacted value"): the library has `Redacted<T>`, compared by value and printed `<redacted>`. The shim's codecs mark upstream's `Redacted` values `{"~redacted": json}`, and the binding's values print them `<redacted>` while comparing the value. The test passes.
- **D3. A partial state check could not show what it expected** (Story.test.ts "a partial state that does not match fails"): the library's `state` and `view` take a pattern (`Matches<T>`) whose `Debug` form is what a failure shows as expected; the binding's `partial` is one. The test passes.
- **D4. `advance` by a negative or non-finite duration was refused before the story ran** (Story.test.ts "advance by a negative duration fails", "advance by something that is not a duration fails"): the library's `advance` takes an `Advance` (`By`, `Back`, `Invalid`), and the last two fail at their step: `Advance: the clock only moves forward, not by -1h`, `Advance: Infinity is not a duration`. Both tests pass.

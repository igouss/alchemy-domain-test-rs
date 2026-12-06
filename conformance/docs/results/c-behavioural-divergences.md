Up: [conformance/RESULTS.md](../../RESULTS.md)

## (c) Behavioural divergences

None found in this run.

### C1 (resolved). The first order the runtime explored was not upstream's

- **Tests (3), all in StoryOrder.test.ts:** "a story runs each order of two writers to one stream", "an ordered then fails, every time, in the order it does not hold", "an outcome that depends on the order fails in the order that changes it". All three pass now.
- **Before:** a saga's `Settle` triggers the `Settlement` policy, which writes the Registry, while the saga's next activity hashes (Web Crypto), then sends `Admit` to the same Registry. Upstream explores `Recorded → Admitted` first; Rust explored `Admitted → Recorded` first, so a story whose `then` holds only in upstream's first order failed in Rust's first order, with `order: []`.
- **Now:** a policy's reaction to one event is one turn, sends and all (only a saga yields at a send, `src/runtime/effects/`), and reads and view folds were not writes, so they ordered nothing (since wave 5 a unit that reads what another writes is ordered against it, which changed none of these tests). The first order explored is upstream's; the failure these tests expect comes in the second, with `in another order of concurrent work: saga Process/subject → Admit (step 2) ran before policy Settlement ← Settled (Subject/subject#2)`. The driver's `Busy` rule (a task waiting for its host keeps its turn) is unchanged, and its own test in `src/runtime/drive.rs` still passes. The binding now releases its hold once the host is idle when the handler has effects in flight (D1 below); with nothing in flight it holds as before. The three StoryOrder tests pass with it.


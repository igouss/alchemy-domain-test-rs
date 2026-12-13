Up: [README.md](../README.md)

## Running a model outside a story

A `Host` (module `host`) runs a model outside a story, driven by its embedder: a server, a REPL, a test that is
not a story. It runs on the runtime a story runs on, through the same operations a story's steps use, so a
model behaves the same in both.

```rust
# use alchemy_domain_test::host::{Caller, Host, SendOptions, block_on};
# use alchemy_domain_test::prelude::*;
# use bank_domain::*;
# async fn fraud_api(_: Score) -> Result<Scored, ScoringUnavailable> {
#     Ok(Scored { risk: 0.1 })
# }
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let host = Host::builder(bank()?)
    .adapter::<Score, _, _>(|score| async move { fraud_api(score).await })   // each external operation
    .provide(CurrentActor::System("bank".into()))                           // what every call is given
    .build()?;

let sam = Caller::new().provide(CurrentActor::Customer("sam".into()));      // over what the host provides
let open = OpenAccount { account_id: "a-1".into(), owner: "sam".into(), tax_id: Redacted::new("tax-sam".into()) };
host.send_with(open, SendOptions::id("open-a-1").by(sam))?;
let receipt = host.send(DepositMoney { account_id: "a-1".into(), amount: Cents::new(500) })?;
block_on(host.settle())?;                                                   // policies, sagas and due commands run now
let summary = host.view(AccountSummary, "a-1")?;
# assert_eq!(receipt.reply, Balance { balance: Int::new(500) });
# assert_eq!(summary.map(|summary| summary.balance), Some(Int::new(500)));
# Ok(())
# }
```

- **Nothing runs until the embedder settles.** A send decides and commits; the policies, saga steps and due
  commands it makes ready run on `settle().await`, in the order they were queued, until nothing is left. <!-- test: tests/platform/host/settling.rs::the_policies_that_are_ready_run_in_the_order_they_were_queued -->
- **One clock, which only the embedder moves.** Moving it runs nothing by itself: what fell due runs on the next
  settle. An embedder on a real clock sleeps until `next_wake()`, sets the clock and settles. <!-- test: tests/platform/host/schedules.rs::a_timer_fires_once_the_clock_reaches_it_and_not_before -->
- **Request contexts are checked as a call runs, not as it compiles,** unlike a story's: a caller's services are
  laid over the host's, so a caller's type cannot say what a call carries. A call without a context it declares is
  a defect naming it. <!-- test: tests/platform/host/commands.rs::a_command_sent_without_its_context_dies -->
- **No stubs.** A host has no story to answer a call, so each external operation the model calls needs an adapter.
  <!-- test: tests/platform/host/control.rs::a_call_to_an_operation_the_host_has_no_adapter_for_dies -->
- **What happened** is read back: the failed policies and projections, the saga runs that died, and every
  commit in order. <!-- test: tests/platform/host/control.rs::every_commit_is_read_in_order -->

The wasm binding's `createHost` is this host for a model defined in JavaScript (see
[`wasm/README.md`](../wasm/README.md)). Not ported: upstream's Durable Objects platform, its real-clock mode,
reads that wait to catch up (after a settle every view and projection is caught up), and calls from several
threads (a host is single-threaded, as the runtime is).

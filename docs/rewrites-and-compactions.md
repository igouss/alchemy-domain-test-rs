Up: [README.md](../README.md)

## Rewrites and compactions

A rewrite changes the events an instance has already recorded: to remove personal data, or to correct what
should never have been stored. Its value is its input; `event` keeps (`Some` of the same event), replaces
(`Some` of another) or removes (`None`) each stored event of the variants it `CHANGES` (every one, unless said
otherwise), given its envelope; it keeps the others:

```rust
#[derive(Clone, Debug, PartialEq, Message, Block)]   // a rewrite and a compaction are named by `#[derive(Block)]`
pub struct ForgetOwner { pub customer_id: Str }

impl Rewrite for ForgetOwner {
    type Aggregate = Account;
    const CHANGES: Variants<AccountEvent> =              // upstream's `events`: the variants it may change
        variants![AccountEvent::AccountOpened, AccountEvent::BalanceBroughtForward];
    fn event(&self, event: &AccountEvent, _: &Envelope<'_>) -> Option<AccountEvent> {
        match event {
            AccountEvent::AccountOpened { customer_id, tax_id, .. } if *customer_id == self.customer_id => {
                Some(AccountEvent::AccountOpened { customer_id: customer_id.clone(), owner: Str::default(), tax_id: tax_id.clone() })
            }
            ..                                           // the owner a roll-up carries, the same way
            other => Some(other.clone()),
        }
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

Model::builder("Bank")
    .rewrite::<ForgetOwner>()                    // a rewrite's value is its input: named by type
    .rewrite::<DeleteAccount>()                  // const DELETES: bool = true;
    .compaction(BringForward, |_| BringForward)  // or |r| Archive { bucket: r.shared() }, built per run

Story::new()
    .given(&sam, [opened("sam"), AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
    .rewrite(&sam, ForgetOwner { customer_id: "sam" })
    .view(AccountHolder, "sam-1", Holder { owner: Some(Str::default()), .. })
    .compact(&sam, BringForward)
    .then(&sam, [AccountEvent::BalanceBroughtForward { .. }])
```

- A rewrite refolds the instance's state from its kept events. Sequence numbers never change: a removed event
  leaves a gap, and the next commit continues from the version. If the state breaks one of the aggregate's
  `invariants()`, nothing changes and it is refused with `InvariantBroken` (the story fails `Rewrite: X would
  leave Account/a-1 breaking its invariant 'NeverOverdrawn'`). A delete (`DELETES`) removes every event, the
  state and the commands scheduled on the instance, and keeps the version; it breaks no invariant.
- Then every view is rebuilt from the events as they are now, including the copies of events a compaction
  removed. Each projection is handed every input that changed (`Rewrites<S>`, listed with `.rewrites::<S>()`
  after `.from::<S>()`), as upstream's in-memory platform takes a rewrite's revisions (InMemory.ts `reviseIntake`,
  Kernel.ts `projectionRewrites`): an input whose event, source state or routes to its key changed, or that the
  key is no longer given, is a new row of the key's input log, one `Rewritten` per route the key had or has, with
  the event `before` and `after` (`None` where the key was not given it on that route before, or is no longer),
  the source's state now (`None` for an event that is gone) and the row's position, after every input the key
  was given before. An event a rewrite newly gives a key is an ordinary input there, handed to `project`.
  `writes.replace(St, events)` replaces what the projection appended to a stream for that input (upstream's
  `reviseEntries`, Platform.ts): entries keep their seq, extra ones go, extra events are appended.
  `writes.append(St, event)` appends after every entry the key has, as upstream admits it (InMemory.ts
  `admitStreamWrite`: the row is after the key's last). Policies and sagas are not told: what they did has
  happened.
- A rewrite reaches each projection given a variant it `CHANGES` (a projection's `ON`), from its aggregate or from
  a view built from it, whose state rides on every event the view emits, so a view reached reaches whatever it
  feeds (upstream's `rewriteReach`). A delete changes every variant. Each run of the model
  builds its handlers first, and a projection a rewrite reaches that does not follow it (no `Rewrites<S>` for that
  source) refuses the model then, with every such pair (upstream's `MissingRewriteHandler`, as its Layer is
  built): a story fails with that `DefinitionError` before its first step, and `HostBuilder::build` answers
  `BuildError::Refused`. A rewrite that does nothing is still written down.
- A run is named by an id; a run with an id the instance has seen changes nothing and returns its receipt
  (`RewriteReceipt { stream, rewrite_id, changed }`). `RewriteOptions` (upstream's `Rewrite.Options`) is the
  one set of options of every caller: `RewriteOptions::id("forget-1")` names the run, and without one the caller
  names it (`story:<step>` in a story, the next id of the step in a policy or saga, `host:<n>` on a host).
  A story's `rewrite_with`, `cx.rewrite_with` and a host's `rewrite_with` take it.
- `quietly()` before a story's `rewrite` or `compact` (upstream's `quietly`): the `then`s after it see nothing of
  it, neither the events it replaced nor the roll-up. It is a story's alone: a host has no `then`s.
- A compaction's `after_events` (upstream's `after: { events }`, an option of its implementation, `Compacts<C>`):
  past that many events since it last compacted, an instance compacts by itself after its own commit. A lossy
  roll-up there changes nothing; a failing `archive` is one of the run's failures (the commit stands).
- `rewritten(receipt)` (upstream's `client.rewritten`, on a host): upstream waits until every consumer took the
  rewrite. Here the views and projections take it before the rewrite returns, so it answers at once: `Ok`, or
  `NeverRan` (no run under that id on the instance) or `Untaken` (a projection failed taking it, with the
  failures).
- A compaction commits its roll-up, hands what it replaces to its implementation's `archive` (an `Err` is a
  defect), then removes it. The roll-up is the declaration's (`Compaction::rollup`, upstream's `rollup`); where
  the events go and when an instance compacts by itself are the implementation's (`Compacts<C>`, upstream's
  `toLayer` and its options), which each run builds with the factory `.compaction(C, make)` was given.
  Folding the roll-up from the initial state and from the current one must give the state back, or it is
  refused with `CompactionLossy`. Views and projections receive the roll-up like any other event, except a
  view key that already folded the events it replaces, which keeps what it built. Policies never receive it.
- From a policy or a saga: `cx.rewrite(&instance, rewrite).await` and `cx.compact(&instance, C).await` (the run's
  own implementation of `C` archives).
  In a story, a `then` after a `rewrite` or `compact` step sees what commits after it, and what was new
  before it; the roll-up is new.


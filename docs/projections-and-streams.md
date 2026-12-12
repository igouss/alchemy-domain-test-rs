Up: [README.md](../README.md)

## Projections and streams

A projection consumes events into a store it owns: a table, an index, or a stream. It holds its store (as a
policy holds its ports), lists its sources and the streams it writes, and implements `Projects<S>` per source:

```rust
use alchemy_domain_test::projection::{Input, StreamWrites};

impl Projection for Ledger {
    const NAME: &'static str = "Ledger";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources
            .from::<Account>()
            .rewrites::<Account>()   // see "Rewrites and compactions"
            .from::<Transfer>();
    }
}

impl Projects<Transfer> for Ledger {
    const ON: Variants<TransferEvent> = variants![TransferEvent::TransferRequested];   // upstream's `on`
    fn keys(_: &Ref<Transfer>, event: &TransferEvent, (): &()) -> Vec<To> {
        match event {
            TransferEvent::TransferRequested { from, to, .. } => {
                vec![To::route("out", from.clone()), To::route("in", to.clone())]   // a transfer lands on both accounts
            }
            _ => Vec::new(),
        }
    }
    fn project(&self, input: &Input<'_, Transfer>, writes: &mut StreamWrites) -> Result<(), Defect> {
        self.store.upsert(..);                                           // keyed by input.envelope.stream and seq
        Ok(())
    }
}

Model::builder("Bank")
    .projection(|r| Ledger { store: r.shared() })   // each run its own Rc<LedgerStore>
    .projection(|_| AccountCards)                    // sources.from::<Emitted<AccountSummary>>().writes::<AccountCard>()
    .guarded_stream(AccountCard, |_| AccountCard) // its owner and agents read it: "Who reads a view" in views.md
```

- `ON` names the variants of the source's events it consumes (every one, unless said otherwise); `variants!`
  takes each by its path (`AccountEvent::Opened`, `crate::events::AccountEvent::Opened`) and checks, as it
  compiles, that each is a variant of one event enum whose `#[derive(Message)]` lists it (its `VariantTags`):
  a hand-written `tag` cannot drift from the variants named. The projection is given the events of those
  variants by their tags, a variant's name or the tag `#[message(tag = "..")]` gives it. A rewrite reaches the projection only through them (see
  "Rewrites and compactions").
- An `Input` carries the key and route it was routed to, the source, the event, the source's state (a view's,
  or `()`), the event's `Envelope` (for a view's event: `View/key`, its emission's number, and the command
  that caused it) and its `position` in the key's input log (routes to one key share it).
- Inputs are handled one at a time, in order per key, as the event commits: a projection is a read, like a view
  fold, and orders nothing. History (`given`) reaches projections. An `Err` from `project` is a defect, and the
  story fails with `a policy or projection failed: projection Ledger ← .. died: ..`.
- A stream is a keyed, append-only log. `writes.append(AccountCard, event)` appends to the input's key, and
  `writes.replace(AccountCard, events)` replaces what was appended to it for the input (see "Rewrites and
  compactions"); either handler may do either, applied in the order written, as upstream's `Stream.append` and
  `Stream.rewrite` may be called in either (Model.ts `streamHost`). Only the stream's one writer may write (a
  stream with two writers is a `DefinitionError`, as is a stream not in the model). Read it with the `streamed` steps, `World::entries(St, key)` in a rule, or `Effects::entries`.
- Upstream runs a projection at least once per input: make its writes idempotent. A story hands each input over
  once.
- A model holds factories, not handlers. Each run of it (each order of concurrent work a story explores, each
  sequence `Verify` runs) builds its policies, projections, queries, sagas and compactions afresh, over one new
  `Resources` per run, as upstream builds a story's Layer per order: no run sees what another wrote. A store
  its projection writes and its queries read is `r.shared::<LedgerStore>()` in each one's factory
  (`projection(make)`, `policy(make)`, `query(Q, make)`, `paged_query(Q, make)`, `saga(S, make)`,
  `compaction(C, make)`). A handler that shares nothing ignores them (`.projection(|_| AccountCards)`), and
  each run builds a new one the same way. Registering never builds one: `sources` is a function of the type. A story checks the run's store with
  `.resource::<LedgerStore>(|ledger| ..)`, which fails the step when no handler shares one or the check fails.


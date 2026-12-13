Up: [Proving an aggregate's rules](../proving-rules.md)

## Short of upstream's prover

- **Suggested invariants** (`Suggest.ts`): when a proof fails from an unreachable state, upstream proposes an
  invariant every command keeps that would make the rule proved. Not done. The report only says "say so in an
  invariant".
- **Induction over histories** (`Induction.ts`) and **relations** (`Relations.ts`): model-wide rules and
  relations across aggregates (`ModelBuilder::relation`) are only checked (`Unproved::Relation`).
- **Rewrites and compactions** (`Prove.rewriteProved`/`compactionProved`): not proved. A story refuses a rewrite
  whose replacement breaks an invariant when it runs one, as upstream's kernel does; nothing proves one ahead.
- **`unread`/`unkept`**: no analogues. A field's range is Rust code the prover runs (`Symbolic::allowed`), so none is unread; schema fit itself is proved ("the state stays one its type allows", `Proof::fits`), as upstream's `Row.fits`.
- **The conformance table**: there is no per-feature account of what the reader follows. Here that is
  `NotTranslated` at the line.
- **Decisions** (above): not ported.

### Planned

Ranked by gain per risk; each is a feature to build, as decisions are (above).

1. **Symbolic durations and `DateTime.distance`** (Prove/internal/Library.ts, Time.test.ts): a `Timestamp` moves
   by a concrete `Duration` only, and two cannot be subtracted. Design: a span of symbolic milliseconds,
   `Timestamp - Timestamp`, `Timestamp ± span`, and its arithmetic and comparisons. M.
2. **Suggested invariants** (Suggest.ts): above. M.
3. **Proving rewrites and compactions** (Prove.ts `rewriteReport`, `compactionReport`): fold the events and the
   rewritten ones symbolically, and compare. M-L; after rewrites run in `Verify`'s sequences
   ([docs/not-ported-planned.md](../not-ported-planned.md)).
4. **Relations and model invariants** (Relations.ts, Induction.ts): above. L.
5. **Decisions** (Prove.ts `decision`): [decisions-not-ported.md](decisions-not-ported.md). L.

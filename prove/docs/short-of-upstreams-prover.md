Up: [prove/README.md](../README.md)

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


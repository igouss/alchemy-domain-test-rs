Up: [Proving an aggregate's rules](../proving-rules.md)

## Limits and soundness

- **Collections.** A `Vec` in the state, command or a context caps every rule of that aggregate at `Bounded`.
- **Loops.** A loop over a symbolic bound ends in `Unknown`.
- **No path merging.** Every branch forks, so independent `if`s are exponential, up to `max_paths`.
- **Multiplication.** Multiplying two symbolic values is slow: the Cart test takes about 9 s, four explorations of
  37 paths each.
- **Strings.** Only equality is followed. Nothing is concretized, so a symbolic value never collapses to one
  model value.
- **Control flow.** The explorer uses panics for it (a path left out, an unsupported operation). User code that
  `catch_unwind`s around domain logic would swallow them. `Verify`'s own catch (a death a sequence reaches) is
  around a concrete sequence, never around a proof.
- **The line of what is not followed.** An operator gives its caller's line through `#[track_caller]`.
  `Debug` and `Display` are called through the standard library, which does not pass the line on, so their
  verdict has no line (`at: None`) and names the command only.
- **Determinism.** It is checked by site and kind of decision. Value-level nondeterminism is caught only if the
  concrete confirmation disagrees.


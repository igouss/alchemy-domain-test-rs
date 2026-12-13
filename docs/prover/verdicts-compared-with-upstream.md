Up: [Proving an aggregate's rules](../proving-rules.md)

## Verdicts, compared with upstream

| Upstream | Here | Meaning here |
| --- | --- | --- |
| `Proved` | `Proved` | Every feasible path explored, and none breaks it. No shape cut short, no solver `unknown`, nothing unsupported. |
| `Violated` | `Violated(Counterexample)` | A path breaks it, and the real code breaks it concretely too. |
| `Unconfirmed` | `Unconfirmed` | A path breaks it symbolically, and the concrete run does not. That points to a bug in `Int`/`Str` or nondeterminism. No test produces it. |
| `NotTranslated` | `NotTranslated{at,reason}` | The code did something with a symbolic value that is not followed; `at` is the domain's line (`Site`) when known. |
| `Bounded` | `Bounded` | A `Vec` was involved: no list of up to `vec_bound` items breaks it. |
| `Unknown` | `Unknown` | Solver `unknown` (10 s per question), more than `max_paths` paths, or a path longer than `max_depth` decisions. |
| `Misread` | `Misread` | Here: the code took other decisions when run again, so it is nondeterministic. |


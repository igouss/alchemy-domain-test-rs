Up: [The prover](../the-prover.md)

## Tests

| file | what |
| --- | --- |
| `tests/account_proof.rs` | The example bank's `Account` (`examples/bank`, the `bank-domain` crate the library's stories run), on `Int`/`Str` against the real traits. It covers every verdict on it, `dies` for both overflows, `accepted`, and the same code run concretely. |
| `tests/rules/` | One small aggregate per verdict and feature, a file per topic. `verdicts.rs`: `accepted: Some(false)`, a violated transition, a `Vec` rule (`Bounded`), a `match` on an enum state. `not_followed.rs`: a `HashMap` keyed by known values looked up with a symbolic one (violated at the key), `NotTranslated` with the line (`Int::get`) and without (format), `Unknown` for a symbolic loop, `Misread`, every command of a nested `type Commands` list proved in the order listed. `ranges.rs`: an initial state out of its range, so nothing is proved (`Unproved::StartsOutside`). `clock.rs`: `NotTranslated` with the line for `Timestamp::millis` on the clock, a `decide` that reads `cx.now()` and an `evolve` that reads `envelope.at()` proved for every time, a deadline in the command compared with the clock (proved, and violated at a time past it without the check), an `evolve` that stores the commit time, a rule broken at some times only whose printed story reproduces it, `Verify` breaking a rule broken at later times only by sending the counterexample at its time, and leaving one broken before the search starts not proved. |
| `tests/derive.rs` | The derive on every shape, a range kept (proved) against one not kept (violated), `default` fields, and `allowed` (each field in its range, at its default). |
| `tests/upstream/` | Upstream's Verify tests that prove, mirrored (classified below): Counter proved and searched in one call, Escrow's rule true and not proved and Covered's proved, Counter's transitions proved and broken (one reads the command, one the sender), Gap's command that leaves the range, Deny's command never accepted, Lease's times and clock. |
| `tests/verify/` | `Verify` with the prover, a file per topic. `proved.rs`: `Proved`, `require_proved`, a listed command nothing or only a policy sends proved against, a command the aggregate does not list decided by nothing. `not_proved.rs`: a decision gap, a service gap, `NotTranslated` for formatting (no line), never accepted. `unreached.rs`: a rule checked with its counterexample. `account.rs`: the example bank's account broken by the command its proof found, its death shown. `contact.rs`: the example bank's `ContactDetails` proved over sealed values, and one without its subject check shown the command that breaks it (upstream's Sealed.test.ts). (`Deaths::Shown`/`Fail`, a death a sequence reaches, and a hand-written prover that leaves a command out are tested in the library, `src/verify/tests/deaths.rs` and `prover.rs`, with a stub prover.) |
| `tests/lock/` | Lock files (above): `main.rs` keeps, relocks and refuses them; `reads.rs` is what a lock reads of a rule: one no prover reads, kept as written, and its text changed; a transition over the command and its sender, one over the events, and one over the events of an aggregate that lists no commands, kept as written only. |

The library's own `cargo test` covers `Verify`'s side with a stub prover (of the crate-private trait `Verify` takes a prover through) and no solver
(`src/verify/tests/`): proved, why not, never accepted, two provers of one aggregate, a command a prover
leaves out, deaths a prover finds and a death a sequence reaches, a rule locked as written only, and a report
that is `Send + Sync`. It also covers the lock file format. The prover's own tests run only
with `--features prove`.


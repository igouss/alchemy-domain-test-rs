Up: [Proving an aggregate's rules](../proving-rules.md)

## Measured timings

All on this machine, `cargo test -j4 --features prove` (the prover's test binaries), test profile, the tests of a file running in
parallel (so a proof's time is approximate; the report prints each run's own):

| | time |
| --- | --- |
| Account: 4 commands, 1 invariant, 1 transition | about 0.9 s |
| Count: 3 commands, 1 invariant, 1 transition | about 160 ms |
| Orders: enum state, 2 commands | about 190 ms |
| Tallies: 5 commands that are not followed or are nondeterministic | about 0.5 s |
| Cart: `Vec` bound 2, `price * quantity` | about 9 s |
| `tests/verify/`: 11 tests, proofs and searches | about 3 s |
| `tests/lock/`: 11 tests | about 0.5 s |
| `tests/upstream/`: 10 upstream mirrors, proofs and searches | about 0.5 s |
| the library's `tests/verification/upstream/` (no solver): 11 upstream mirrors | about 0.05 s |
| the whole crate's tests | about 15 s wall clock, z3 and the tests already built |

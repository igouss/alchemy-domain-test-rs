Up: [conformance/RESULTS.md](../../RESULTS.md)

## Tests that never reached the runner

These tests pass under IMPL=wasm without calling the shim's story. They exercise upstream only.

The two right-hand columns come from a heuristic read of each test body:

- client and host calls such as `.send(`, `.get(` or `.schedule(`;
- Saga's two "a step that runs again …" tests, which call clients through a helper.

| file | never called the shim's story | body calls clients/hosts directly (`.send`, `.get`, `.schedule`, `.start`, Api clients, ...) | other (model construction checks, Api/CLI wiring, key stores, seam checks) |
| --- | ---: | ---: | ---: |
| Domain/DecisionApi.test.ts | 3 | 1 | 2 |
| Domain/Key.test.ts | 2 | 2 | 0 |
| Domain/Projection.test.ts | 6 | 5 | 1 |
| Domain/Query.test.ts | 12 | 7 | 5 |
| Domain/Rewrite.test.ts | 36 | 35 | 1 |
| Domain/Saga.test.ts | 3 | 3 | 0 |
| Domain/Schedule.test.ts | 10 | 10 | 0 |
| Domain/Story.test.ts | 3 | 2 | 1 |
| Domain/Telemetry.test.ts | 2 | 2 | 0 |
| Domain/Vault.test.ts | 17 | 11 | 6 |
| seam/seam.test.ts | 3 | 0 | 3 |

### Which of them use upstream's InMemory, and what the port's host covers

The port now has a host (the library's `Host`, `src/host/`, and the binding's `createHost` over its
by-name methods, `wasm/README.md`), but the rig does not route these tests to it, so **the number of tests that
run on the Rust runtime is unchanged: 153**. The rig's only seam is the alias of
`@alchemy.run/domain/Story`; these tests never call `Story.make`. Routing them would mean aliasing
`@alchemy.run/domain/InMemory` as well, which moves every test that uses InMemory at once (no per-test or
per-capability fallback), and upstream's `Platform` contract is not what the port's host is (below).

**Census.** A run of the story suite (IMPL=wasm, the `integration-domain` project, results unchanged) with
the real InMemory wrapped in logging proxies (every call on its `Platform`, on the host `platform.model`
returns, on the stores the host hands out and on the Kernel kits the platform is given), per test. It logged
66 tests. Two of them never called `platform.model`: "Domain rewrites, Durable Objects > a rewrite changes
the events, ..." and Vault's "in a story > the test Vault seals ..." (which runs on the shim). Their entries
are deliveries still running from an earlier test (an in-memory Rewrite test, an in-memory Vault test),
logged under the name of the test running when they ran. One test the proxies could not see uses InMemory too: Vault's "keys in
the in-memory host, under a root key" builds `VaultLive` over `HostKeyStore`, which reads InMemory's
`platform.keys` (a property, not a call). So **65 of the 97 depend on InMemory's Platform**: 64 build a
model on it, 1 keeps its vault's keys in it. The other 32 run on Durable Objects (Rewrite 16, Vault 4), use
other key stores (Vault 6, 2 of them over Durable Objects), are Schema or WebSocket checks (Query 1, Story 1, Telemetry 1), or are the
seam's (3).

Per file, of the tests that never reached the shim: how many use InMemory, which a test (in `tests/platform/host/`
unless named otherwise) now runs on the port, on its host unless said otherwise (read against upstream's body: same scenario, same assertions in substance),
and why the others cannot run on the Rust runtime.

- **Rewrite.test.ts (36): 20 use InMemory; 16 have host mirrors.** The 14 tests of "Domain rewrites, in
  memory" (tests/platform/host/rewrites.rs: `a_rewrite_changes_the_events_the_state_every_view_and_every_projection`,
  `a_rewrite_runs_once_per_id_and_changes_nothing_the_second_time`,
  `a_rewrite_that_breaks_an_invariant_changes_nothing`, `deleting_an_instance_removes_it_from_every_view_and_projection`,
  `a_rewrite_that_moves_an_event_to_another_key_takes_it_from_one_and_gives_it_to_the_other`,
  `deleting_an_instance_empties_the_views_and_projections_built_from_it_alone`,
  `a_rewrite_of_one_instance_folds_a_key_fed_by_hundreds_of_them_again`; tests/platform/host/commands.rs:
  `a_command_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now`; tests/platform/host/compactions.rs:
  `a_compaction_replaces_the_history_with_its_roll_up_and_hands_over_what_it_removes`,
  `a_view_fed_by_many_instances_keeps_what_it_built_when_one_of_them_compacts`,
  `a_rewrite_after_a_compaction_reaches_the_events_a_view_kept`,
  `a_rewrite_after_a_compaction_that_moves_an_event_takes_the_kept_copy_from_one_key_and_the_roll_up_reaches_the_other`,
  `deleting_an_instance_that_has_compacted_empties_the_views_built_from_it`,
  `an_instance_compacts_by_itself_once_it_holds_more_events_than_its_compaction_allows`) and "Domain rewrites
  and decisions, in memory" (tests/platform/host/decisions.rs
  `a_decision_sent_again_after_a_rewrite_answers_with_its_events_as_they_are_now`). Cannot run on the port:
  the 16 on Durable Objects (the 15 of the two "Durable Objects" describes, and "data stored before them",
  which migrates rows of the Durable Objects sim disk; that platform is not ported); the 4 with a consumer
  behind ("Domain compactions, a consumer behind", the 2 of "Domain rewrites, a consumer behind", "a key
  still reading its history": each stalls a view or a backfill mid-history, and the port's views and
  projections take every commit and every rewrite as it happens, so none is ever behind). "the model" (a
  projection a rewrite reaches without a rewrite handler refuses the model as its handlers are built) has a host
  mirror: tests/platform/host/refusals.rs `refuses_to_build_when_a_projection_a_rewrite_reaches_has_no_rewrite_handler`
  (16 host mirrors).
- **Schedule.test.ts (10): 10 use InMemory; 7 have host mirrors** (tests/platform/host/schedules.rs:
  `schedule_returns_the_command_id_and_when_it_is_due_to_cancel_it_by`,
  `a_schedules_id_is_its_own_a_command_sent_under_the_same_id_does_not_stop_it`,
  `unscheduling_again_fails_with_already_cancelled_until_it_is_scheduled_again`,
  `unscheduling_an_id_that_was_never_scheduled_fails_with_not_scheduled`, and
  `scheduling_again_after_the_command_ran_arms_it_again`, which mirrors "unscheduling a command that ran
  fails with AlreadyExecuted" too; "an unscheduled command never fires" in
  `an_unscheduled_command_never_fires_on_the_host_s_clock`, and on a host of a model defined at
  run time, src/dynamic/binding/tests/hosts.rs `a_command_scheduled_by_value_fires_when_due_unless_cancelled`, both on the
  host's clock: upstream's waits 20 ms of real time). Cannot run: the two "a step that runs again ..."
  (an activity that fails its first attempt and is retried, so its step runs twice: the port has no
  activities and never runs a saga step again), and "a timer that wakes before it is due sleeps again and
  fires" (InMemory's platform clock and its timers' clock are two clocks, and a timer that wakes 1 ms early
  by the platform's must sleep again; a host has one clock, which only its caller moves, so that cannot
  happen; `a_timer_fires_once_the_clock_reaches_it_and_not_before` checks the one-clock edge, not this).
- **Saga.test.ts (3): 3 use InMemory; 1 has a host mirror** ("starting a saga twice runs it once, and its
  client reads the result": tests/platform/host/sagas.rs `starting_a_saga_twice_runs_it_once_and_its_client_reads_the_result`).
  Cannot run: the two "a step that runs again" (upstream's workflow engines replaying a step, on InMemory
  and on Effect Cluster).
- **Query.test.ts (12): 11 use InMemory; 2 have mirrors, and 1 a mirror in part**, refused by the model's
  `build` before any host is (tests/stories/failures/definitions.rs `a_declaration_lists_every_problem`, its rows
  QueryLonely and QueryTwice; in part, its row QueryBroken, which has four of upstream's five problems: a
  paged query with no `success` cannot be declared, a paged query's row type being fixed). Cannot run: the 4 consistency
  tests ("waits for every receipt it is given", "waits for a view in waitsFor", "judges a caller on the state
  after the write it waits for", "a projection catches up to a client's receipt": `waitsFor`, `atLeast` and
  `caughtUp` waiting, where the port is always caught up after a settle); the Api one and the 3 through
  Foldkit (transport). The twelfth, "a query that reads projections declares ConsistencyTimeout on the wire",
  is a Schema check.
- **Projection.test.ts (6): 6 use InMemory; 1 has a mirror** ("refuses a second writer for one stream",
  refused by the model's `build`: tests/stories/failures/definitions.rs `a_declaration_lists_every_problem`, its
  row TwoWriters). Cannot run: "batches a key's inputs and
  reads your own write with caughtUp" (a batch held open by `waitMillis`, and `caughtUp`), the 3 waits
  (`waitsFor` through the projection, `caughtUp` over views, `caughtUp` on the story platform), and "serves
  a stream through an Api" (transport, and reading a stream by `list`, `read` and `tail`).
- **Vault.test.ts (17): 7 use InMemory; 1 has a host mirror** ("a scheduled command is stored sealed",
  tests/history/vault/sealing.rs `a_scheduled_command_is_stored_sealed`, on the test vault). The 4 of "in memory" go
  through the model's Api (`clientInProcess`) with upstream's live vault (`VaultLive` over `MemoryKeyStore`),
  and "keys in the in-memory host, under a root key" keeps the keys in InMemory (`HostKeyStore`): the port has
  neither Apis nor a live vault or key store, only the test vault. Three of the 4 are told as stories on the
  test vault (tests/history/vault/sealing.rs: `a_sealed_command_sent_again_with_the_same_id_and_input_answers_its_first_receipt`,
  `shredding_a_subjects_key_leaves_every_copy_unreadable_and_changes_no_event`, and the first, sealed before
  anything is stored, by the "in a story" one's port). "a model with no Vault stores nothing ..." cannot be
  expressed (the port's runtime always has its vault); "a plain value that reaches an event outside a command
  is never stored" goes through `import`, not ported, and is told with a `given`
  (`a_plain_value_that_reaches_an_event_outside_a_command_is_never_stored`). The other 10: Durable Objects (4), key
  stores other than InMemory's (5, 2 of them over Durable Objects), and a value sealed in server code (1,
  under `VaultLive`).
- **DecisionApi.test.ts (3), Key.test.ts (2), Story.test.ts (3): 3, 2 and 2 use InMemory; none can run.**
  A decision through an Api, the CLI and an agent's tool; a view keyed by a schema read, watched and
  listed (`watch` and `list` are not ported: a host reads one key), and served through an Api; an Api's
  command middleware and its view reads. Apis are upstream's transport and are not ported. Story's third
  is a Schema check.
- **Telemetry.test.ts (2): 1 uses InMemory; it cannot run.** "a batch that merges flows names each flow"
  needs a manual InMemory host whose projection batches inputs from two flows (a batch held across commands is not ported); "a
  live read carries the caller's span" checks the WebSocket Api client's request.
- **seam.test.ts (3):** checks of the switch itself.

So 28 of the 65 have a mirror that passes on the port's host (`cargo test`, tests/platform/host/ and tests/history/vault/): Rewrite 16,
Schedule 7, Saga 1, Query 2, Projection 1, Vault 1; and one more in part (Query's every problem at once); none of them runs in the rig.

**What the rig switch would need.** Aliasing `@alchemy.run/domain/InMemory` to a module over `createHost`
would have to be upstream's `Platform`, for all 65 at once. That contract runs the other way round from
the port's host: upstream's `platform.model` is handed the model's Kernel kits (its `decide`, `evolve`,
`deliver`, `history`, `rewrite`, `rollup`, ... built by upstream's runtime) and must answer with stores
that run them, while the port's host runs its own `decide` and `evolve` from the binding's model
definition. The census counts what the 66 called: on the stores `aggregate.send` (892), `state`, `tail`,
`events`, `rewrite`, `rewriteStatus`, `compact`, `import`, `schedule`, `unschedule`; `view.read` (395),
`receive` (2363), `changes`, `list`, `tail`, `revised`; `projection.receive`, `checkpoints`, `revised`;
`stream.append`, `advance`, `revise`, `read`, `tail`, `list`; `decision.send`; `policy.receive`; and of the
kits `aggregate.handle`, `deliver`, `revise`, `rewrite`, `recall`, `deletes`, `broken`, `record`, `seed`,
`rollup`, `reached`, `view.observe`, `apply`, `deliver`, `history`, `refold`, `revise`, `recall`,
`projection.run`, `history`, `decision.reads`, `decide`, `policy.run`, plus `host.history` (a backfill
plan). Beyond the stores, the switch needs upstream's WorkflowEngine (activities retried, steps replayed),
key stores (`platform.keys` for `HostKeyStore`, behind `VaultLive`), projection batches held open by
`waitMillis`, consumers that start behind their history (backfill), `import`, and the Api and `watch`
transports. None of these is ported, so the switch is blocked: at best 27 of the 28 mirrored tests could pass on
the port's host (the Vault one reads through the model's Api), and the other 38 would fail (among them that one,
and the one mirrored in part: the port has no `PagedWithoutSuccess` to report).


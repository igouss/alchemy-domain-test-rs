Up: [What is not ported](what-is-not-ported.md)

## Planned

What upstream has, checked at its HEAD, that would make a DDD test better and is not ported yet, in the order it
is planned: what runs first, then `Verify`, then the prover. Each is a feature to build, not a shortcut taken
in what is ported. The prover's are also in
[prove/docs/short-of-upstreams-prover.md](../prove/docs/short-of-upstreams-prover.md).

Each section is a step of the plan, named in its heading before the colon. `cargo xtask gates full` counts the
cases each step holds (CONTRIBUTING.md, the `traced` check).

### P2b: A rule over what a projection was given

Upstream's `bank.Ledger`, the bank's `LedgerIsGivenEveryDeposit`: a `World` holds instances and their events,
views, what they emitted and streams, not a projection's inputs.

### P3: Reads that catch up

Here a story's reads are always caught up, and a view applies each event as it commits: `atLeast` (a story's
reads are always caught up; `waitsFor` is declared and checked, and waits for nothing), and a command's
`strong` consistency, which only matters to a view that lags: a view folds each event as it commits, so no read
times out (`ConsistencyTimeout`). A projection's `batch` hands the handler up to `size` inputs of one key at
once (Projection.ts `Options`). In upstream's story (manual `InMemory`, InMemory.ts `process`) `wait` never
applies: a probe with `size: 100` saw a `given` of three events reach the handler as one batch of 3, and each
event a `when` commits as a batch of 1, two events of one command included (sizes `[3, 1, 1, 1]`). The runtime
hands every input over as its event commits, so a story differs only in the `given`, which it hands over one
input at a time. <!-- test: tests/platform/telemetry/projections.rs::a_projection_batch_links_to_the_commits_it_handles --> Porting it takes a handler over a batch, which may mix sources, where the typed API has one
`Projects<S>` impl per source; and the telemetry of batches of several inputs (each projection input is a batch
of one, so `domain.correlation_id` is always set and `domain.batch` is 1). And `caughtUp`.

### P4: A consumer behind its history, and live and listed reads

Upstream's in-memory platform outlives the models deployed on it, and a view or a projection added after its
history catches up on it (CatchUp.ts): it folds the events recorded before it, many instances' in time order,
receives what commits meanwhile after its history, says when its history is complete, and no policy acts on what
it replays. And a consumer behind the history a rewrite or a compaction changes (Rewrite.test.ts's "a consumer
behind" and "a key still reading its history"). Here a story's or a host's store is built afresh and never handed
to another model, so no consumer is ever behind.

Of views, a client's live reads, `watch` (a key's state as it changes), `events` and `list` (the events it
emitted, as a feed or a page), and `snapshot` (a key's state with the cursor it is valid at and the fact it
reflects); of streams, `watch` and `events` (a key's entries as they are appended) and a page of `list`. A
client reads a key's state now (`Host::view_as`, a story's `read`), judged by the view's validator in the mode
`get` alone, and lists every entry of a stream (`Host::entries_as`, judged in the mode `list`); a story checks
what a key emitted (`emitted`), unjudged. A read's `where` filter.

### P-predict: A client's prediction

`Aggregate.predict` and `View.evolve` (Aggregate.ts `predict`, View.ts `evolve`), a command decided and folded
where it is sent, with the events, their envelopes and the state the server would record, or its rejection; and
the state a view folds from predicted events. A typed `decide` and `evolve` are functions a client can call with
a `Cx` it makes (`Cx::new`), but nothing stamps the envelopes or routes the view's keys for it.

### P-annotate: Annotations

Of declarations, annotations (`Domain.Annotations`: a declaration's description, and the keys an app adds by
augmenting the interface, Annotations.ts:27). Upstream gives every declaration (a command, an event, a rejection,
an aggregate, a view, a stream, a projection, a policy, a saga, an external system, a query, a model, an Api) an
`annotations` value tooling can walk, an event's and a rejection's also their Schema's (a rejection's
`httpApiStatus` is an Api's, not applicable here). Design: the derives that
declare a block (`Command`, `Message`, the blocks') read the type's doc comment as its description, and an
`#[annotate(key = value)]` attribute for an app's own keys, typed by a trait the app implements; a model lists
each declaration's annotations. S.

### P-reflect: A model's declarations read back

Upstream reads a model's declarations back as values: `Model.commands` (Model.ts:338, the commands a model
answers, in order, a decision's included) and a decision's `reads` (Decision.ts:239, the aggregates it reads, by
name, known without a command). Here reading a model's declarations back as values is not ported: a model's
parts are its types, and a definition error names them. Design: a typed read-back through the model's
definition, the commands it answers and each decision's reads, each by its type's `NAME`. S.

### P6: A saga step that runs again

Of sagas, a step that runs again (`Activity.retry`): a typed run is one `async fn` and no step of it runs again,
so nothing replays the commands a step sent or the commands it scheduled under the ids they had, as upstream's
workflow engines replay a retried step; nor is there a span per replay of a saga run (a run is one span here,
across its waits).

### P7: Fault injection in `Verify`

Upstream's `faults: { redeliver, reorder, rerun }`, each on by default (Explore.ts, Faults.test.ts), which
checks that policies and sagas are idempotent. `reorder`: the exhaustive search tries one other order of two
units that conflict (a story already tries every order); S-M. `redeliver`: a policy's delivery that called an
external system or had a command refused is queued once more, its commands under the same ids, and the calls it
repeats are reported; M. `rerun`: one saga step runs again, as if the run stopped before its result was kept; M.

### P8: Rewrites and compactions inside `Verify`'s sequences

Upstream's `histories` and `allow.lossy` (Verify.ts, Verify/internal/Histories.ts, Histories.test.ts): each
rewrite and compaction applied at each point of each sequence, checking that the invariants still hold and that
views rebuilt after a compaction read as the events do. Design: `Verify::rewrites([..])` given as `commands`
are, `histories(n)` and `allow_lossy([..])`, each change `Checked` at best. L.

### V0: The prover's and the explorer's tests, case by case

Upstream's reader of TypeScript source: the prover's interpreter of `decide`, `evolve` and rules, its models of
the library functions it reads, the files it loads, and the conformance tables, page and skill that quote it. The
port's prover reads Rust (`alchemy-domain-prove`). A read-only step classifies each of these test cases as
mirrored by a Rust test, not mirrorable (an internal of a reader of TypeScript), or a gap the prover's steps
below take; that settles their counts and order.

### P9: Decisions proved

An aggregate's invariants and transitions are proved (see [Proving an aggregate's rules](proving-rules.md)). Of
decisions: upstream's `Prove.decision` proves that a decision keeps the rules of every aggregate it reads, and
its own. A decision's command is checked by the search like any other, its own `transitions` are checked on
every step that records (`Unproved::Decision`), and an aggregate a decision reads keeps its rules unproved
(`Gap::Decision`). [`prove/README.md`](../prove/README.md) says what porting it takes.

### P10: Rewrites and compactions proved

Of rewrites and compactions (upstream proves a rewrite breaks no rule of its aggregate): they are checked, and
not proved.

### P11: Time in proofs

Time moved by a span a command or a state holds, and the span between two times (`DateTime.distance`): a
`Timestamp` moves by a concrete `Duration` only.

### P12: Relations and a model's invariants proved

Of a model's relations (`Domain.Relation`), their proof (Relations.ts, `Verify.model`), and a model's
invariants. A relation is ported as a rule `Verify` checks, as upstream's search does (ModelSearch.ts
`everywhere` checks it over every choice of distinct instances), and stands `Checked` at best
(`Unproved::Relation`). <!-- test: tests/verification/upstream/relation/mod.rs::a_relation_is_checked_and_asking_for_it_to_be_proved_fails -->

### P13: Suggested invariants

Upstream's prover offers suggested invariants, rules a model does not state that hold of it (Assure.test.ts);
the port's prover offers none.

### P14: Coverage in `Verify`'s report

Upstream's `outcomes`, `reached`, `endings`, `failures`, `idle`, `unstarted` and `dead` (Explore.ts,
Explore/internal/ModelSearch.ts): each event or rejection a command can produce, each saga ending and each state
variant, with the shortest sequence that reaches it, or "not reached"; the commands no sequence gets accepted;
the sequence that reaches a `sometimes`, and the summary of the walks (their seed, count and longest). Design:
count them as the search runs, and list them in `Report`. M. And `allow.truncated`: a search whose budget runs
out fails here (`the budget of N sequences ran out`); upstream lets it pass when allowed. <!-- test: src/verify/tests/driver.rs::a_budget_that_runs_out_leaves_the_search_undone --> Design:
`Verify::allow_truncated()`. S.

### P16: Counterexamples as runnable code

Explore/internal/Script.ts: a printed story pastes into a `#[story]` and runs, but its values are their `Debug`
text, so an enum's variants need to be in scope and a value that is a whole argument (an `Int` event) is
written as its type (see [Stories](stories.md)). Design: print values as Rust that compiles, through a derive
beside `Message`. M.

### P17: Telemetry as upstream's

`Domain.rewritten`: a story's rewrite step does not call `rewritten`, as a failure taking the rewrite fails the
step first; <!-- test: tests/platform/host/rewrites.rs::a_storys_rewrite_step_fails_when_a_projection_fails_taking_the_rewrite --> nor are the folds of a rewrite's rebuild of the views traced; and a policy's or saga's
run interrupted when the story ends is not counted in `domain.runs`. <!-- test: tests/platform/telemetry/sagas.rs::a_run_still_waiting_when_the_story_ends_ends_interrupted --> <!-- test: tests/platform/telemetry/defects.rs::a_policy_run_left_on_an_unanswered_call_when_the_story_ends_is_not_counted -->

### P20: Command values a solver picks

Explore.ts: upstream's explorer reads the TypeScript of `decide` and `evolve` and asks a solver for the command
values that take a sequence down each path. Here the search sends the values `Verify::commands` lists, and every
value is the prover's: a proof decides each command over every input, and a command it breaks a rule with joins
the search. <!-- test: prove/tests/verify/account.rs::a_rule_is_broken_by_the_command_its_proof_found --> Picking values by path takes a reader of Rust's `decide`, a second prover beside
`alchemy-domain-prove`. Nor does the search pick what an external system answers a policy: it tries each answer
`Verify::answers` lists, where upstream's solver picks one.

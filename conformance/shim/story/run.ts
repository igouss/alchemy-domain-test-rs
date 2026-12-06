/** One story on the wasm runtime: the host's services, the model's blocks and the steps, defined and run. */
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Scope from "effect/Scope";
import { consumers } from "./blocks/consumers.ts";
import { deciders } from "./blocks/deciders.ts";
import { queries } from "./blocks/queries.ts";
import { revisions } from "./blocks/revisions.ts";
import { sagas } from "./blocks/sagas.ts";
import { overlaps } from "./fx.ts";
import { hostAggregates, hostDecisions, hostProgress, hostStreams, hostViews } from "./host/clients.ts";
import { hostExternals } from "./host/externals.ts";
import { hostSagas } from "./host/sagas.ts";
import { hostVault } from "./host/vault.ts";
import { storyLayer } from "./layer.ts";
import type { Model } from "./model.ts";
import { hits, lastHits, NotPortedMark, notPortedIn } from "./notPorted.ts";
import { makeSession } from "./session.ts";
import { translateSteps } from "./steps.ts";
import { forgetWasm, loadWasm } from "./wasm.ts";

export type Outcome =
  | { readonly kind: "ran"; readonly result: any }
  | { readonly kind: "not-ported"; readonly feature: string; readonly ranWasm: boolean }
  | { readonly kind: "error"; readonly error: any; readonly ranWasm: boolean };

/** One story: define the model, translate the steps, run; each run builds its own handlers. */
export const runOnWasm = (domain: any, options: any, model: Model, steps: ReadonlyArray<any>, outer: Context.Context<never>): Effect.Effect<Outcome, never, Scope.Scope> =>
  Effect.gen(function* () {
    const wasm = yield* Effect.promise(loadWasm);
    const storyHits: Array<string> = [];
    hits.current = storyHits;
    lastHits.current = storyHits;
    overlaps.count = 0;
    yield* Effect.addFinalizer(() => Effect.sync(() => { if (hits.current === storyHits) hits.current = undefined; }));
    const session = makeSession(wasm, domain, options, model, outer);
    // The model's services, in the order upstream's host adds them.
    const { externals, adapters } = hostExternals(session);
    hostAggregates(session);
    hostViews(session);
    hostStreams(session);
    hostProgress(session);
    hostDecisions(session);
    hostSagas(session);
    hostVault(session);
    const { buildRun, releaseRun } = storyLayer(session);
    // The model, for the binding.
    const { aggregateDefs, decisionDefs } = deciders(session);
    const { viewDefs, policyDefs, projectionDefs } = consumers(session);
    const { rewriteDefs, compactionDefs } = revisions(session);
    const streamDefs = model.streams.map((s: any) => ({ name: s.streamName }));
    const { queryDefs } = queries(session);
    const { sagaDefs } = sagas(session);
    const translated = translateSteps(session, steps);
    if (!Array.isArray(translated)) return translated;

    // --- define and run
    let defined: any;
    try {
      defined = wasm.defineModel({
        name: domain.modelName,
        aggregates: aggregateDefs,
        views: viewDefs,
        policies: policyDefs,
        projections: projectionDefs,
        streams: streamDefs,
        queries: queryDefs,
        decisions: decisionDefs,
        sagas: sagaDefs,
        rewrites: rewriteDefs,
        compactions: compactionDefs,
        externals,
        build: buildRun,
        release: releaseRun,
      });
    } catch (error: any) {
      const feature = notPortedIn(error);
      if (feature) return { kind: "not-ported", feature, ranWasm: false };
      if (error?.code === "PANIC") forgetWasm();
      return { kind: "error", error, ranWasm: false };
    }
    // A `host` goes on as it is: the binding says what it does not port.
    const runOptions = { stub: [...session.stubbed.keys()], adapters, ...session.telemetry.options, ...(options.host === undefined ? {} : { host: options.host }) };
    const result = yield* Effect.promise(() =>
      wasm.runStory(defined, runOptions, translated).then(
        (r: any) => ({ ok: true as const, r }),
        (e: any) => ({ ok: false as const, e }),
      ),
    );
    if (!result.ok) {
      const error = result.e;
      if (error?.code === "PANIC") forgetWasm();
      const feature = notPortedIn(error) ?? (storyHits.length > 0 ? NotPortedMark + storyHits[0] : undefined);
      if (feature) return { kind: "not-ported", feature, ranWasm: false };
      // CALLBACK and PANIC come from running the story; INVALID from reading its steps.
      return { kind: "error", error, ranWasm: ["CALLBACK", "PANIC"].includes(error?.code) };
    }
    // A not-ported feature met anywhere in any order (even one a handler caught) voids the outcome.
    const met = storyHits[0] ?? (result.r.ok ? undefined : notPortedIn(result.r.failure.reason));
    if (met !== undefined) return { kind: "not-ported", feature: met, ranWasm: true };
    return { kind: "ran", result: result.r };
  });

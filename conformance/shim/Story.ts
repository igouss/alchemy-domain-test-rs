/**
 * The wasm-backed Story runner: the conformance shim.
 *
 * With IMPL=wasm (the default) every import of "@alchemy.run/domain/Story" in the
 * upstream tests resolves here (vitest.config.ts). The step constructors, the types
 * and StoryFailure are upstream's (steps are plain data); Story.make is replaced: it
 * translates the upstream model into a defineModel call of the wasm-compiled Rust
 * runtime (wasm/pkg) and runs every story there. It never runs upstream's runner.
 *
 * What upstream code still runs, as user code of the model: decide/evolve/reply/keyOf,
 * view folds, the policies', projections' and sagas' handlers built from the story's Layer (on
 * service implementations of story/host/, backed by the wasm Fx object), the Schemas
 * (to encode and decode values that cross into the runtime), and a few pure helpers
 * of @alchemy.run/domain/internal that say how a decision's result is read
 * (decidedAt, settle, rejectionTag, runInstantly, targetId). See README.md, "How the shim works".
 *
 * This file is the entry (the module the tests import) and Story.make; the rest is in story/:
 * run.ts runs one story, session.ts holds what its parts share, host/ the services the model's
 * code calls, layer.ts the per-run build of the story's Layer, blocks/ the model's blocks as the
 * binding takes them, steps.ts the steps, values.ts the codecs, telemetry.ts the runtime's spans
 * and metrics forwarded to Effect's, and trace.ts, fx.ts, notPorted.ts
 * and wasm.ts the instrumentation, the Fx requests, what is not ported and the wasm module.
 */
import { OfStory } from "@alchemy.run/domain/Implemented";
import * as Upstream from "@upstream/domain/Story";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import { overlaps } from "./story/fx.ts";
import { analyse, type Model } from "./story/model.ts";
import { dieNP, lastHits, NotPortedMark, notPortedIn } from "./story/notPorted.ts";
import { runOnWasm } from "./story/run.ts";
import { stepFeaturesOf } from "./story/steps.ts";
import { currentTest, trace, wasmRuns, type TraceRecord } from "./story/trace.ts";

export * from "@upstream/domain/Story";
export { NotPorted } from "./story/notPorted.ts";
export { wasmRuns };

/** Marks this module as the conformance shim (seam/seam.test.ts checks it). */
export const conformanceShim = "wasm" as const;

const make = (domain: any, ...[options = {}]: ReadonlyArray<any>) => {
  let analysed: Model | undefined;
  const story = (...steps: ReadonlyArray<any>) =>
    Effect.suspend(() => {
      const { file, test } = currentTest();
      wasmRuns.started++;
      wasmRuns.byTest.set(test, (wasmRuns.byTest.get(test) ?? 0) + 1);
      overlaps.count = 0;
      lastHits.current = [];
      let removed: ReadonlyArray<string> = [];
      let stepFeatures: ReadonlyArray<string> = [];
      const record = (outcome: TraceRecord["outcome"], ranWasm: boolean, detail?: string, order?: ReadonlyArray<string>) =>
        trace({ file, test, outcome, ranWasm, removed, stepFeatures, ...(detail === undefined ? {} : { detail }), ...(order === undefined ? {} : { order }) });
      const dieNotPorted = (feature: string, ranWasm = false) => {
        const text = feature.startsWith(NotPortedMark) ? feature.slice(NotPortedMark.length) : feature;
        record("not-ported", ranWasm, text);
        return dieNP(text);
      };
      try {
        analysed ??= analyse(domain);
      } catch (error) {
        return dieNotPorted("the shim could not read the model: " + String(error));
      }
      const model = analysed;
      removed = model.removed.map((r) => r.name + " [" + r.why + "]");
      stepFeatures = stepFeaturesOf(model, steps);
      if (model.removed.length > 0) {
        return dieNotPorted("the model has blocks the port lacks: " + model.removed.map((r) => r.why + " (" + r.name + ")").join("; "));
      }
      return Effect.gen(function* () {
        const outer = yield* Effect.context<never>();
        const run = yield* Effect.exit(Effect.scoped(runOnWasm(domain, options, model, steps, outer)));
        if (Exit.isSuccess(run)) {
          const outcome = run.value;
          if (outcome.kind === "not-ported") return yield* dieNotPorted(outcome.feature, outcome.ranWasm);
          if (outcome.kind === "error") {
            record("error", outcome.ranWasm, String(outcome.error?.message ?? outcome.error));
            return yield* Effect.die(outcome.error);
          }
          wasmRuns.finished++;
          if (outcome.result.ok) {
            record("passed", true);
            return;
          }
          const f = outcome.result.failure;
          record("failed", true, f.reason, f.order);
          return yield* Effect.fail(
            new Upstream.StoryFailure({ step: f.step, message: f.message, reason: f.reason, steps: f.steps, events: f.events, order: f.order }),
          );
        }
        const squashed = Cause.squash(run.cause);
        const feature = notPortedIn(squashed);
        if (feature) return yield* dieNotPorted(feature);
        record("error", false, String(squashed));
        return yield* Effect.failCause(run.cause);
      });
    });
  return Object.assign(story, { [OfStory]: () => undefined });
};

/**
 * Upstream's Story with make replaced: steps are upstream's own constructors (plain
 * data), so tests build them exactly as before.
 */
export const Story = { ...Upstream.Story, make } as typeof Upstream.Story;

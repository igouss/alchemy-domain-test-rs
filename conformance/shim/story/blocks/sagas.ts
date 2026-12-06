/** The model's sagas, for the binding: each run's workflow, on the runtime's clock. */
import * as Cause from "effect/Cause";
import * as Clock from "effect/Clock";
import * as Duration from "effect/Duration";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import { DurableClock, Workflow, WorkflowEngine } from "effect/workflow";
import { fxAwait, runInstances } from "../fx.ts";
import type { Built } from "../layer.ts";
import { notPorted } from "../notPorted.ts";
import type { Session } from "../session.ts";
import type { SpanContextJson } from "../telemetry.ts";
import { codecOf, encodeInstance } from "../values.ts";

/** The hidden payload field upstream's saga run reads its cause from (Saga.ts `CAUSE`). */
const CAUSE = "__cause";
/** What started a run, as the binding gives it: upstream's `RunCause`. */
type RunCause = { readonly correlationId: string; readonly trace?: SpanContextJson };

export const sagas = (session: Session) => {
  const { model, time, runEffect } = session;
  const sagaClock = (fx: any): Clock.Clock => {
    const nanos = () => BigInt(time.now) * 1_000_000n;
    return {
      currentTimeMillisUnsafe: () => time.now,
      currentTimeMillis: Effect.sync(() => time.now),
      currentTimeNanosUnsafe: nanos,
      currentTimeNanos: Effect.sync(nanos),
      monotonicTimeNanosUnsafe: nanos,
      monotonicTimeNanos: Effect.sync(nanos),
      sleep: (duration: Duration.Duration) => fxAwait(fx, (f) => f.sleep(Duration.toMillis(duration))),
    } as any;
  };
  const sagaDefs = model.sagas.map((saga: any) => ({
    name: saga.sagaName,
    // Upstream's Saga Layer traces and counts each run around its handler (Saga.ts observeRun).
    observesRuns: true,
    run: async (key: string, input: unknown, fx: any, run: Built, cause: RunCause) => {
      const execute = run.registered.get(saga.workflow._tag);
      if (execute === undefined) throw new Error("the story's layer does not implement the saga " + saga.sagaName);
      const decoded = codecOf(Schema.Struct(saga.definition.input ?? {})).decode(input ?? {}) as object;
      const instance = WorkflowEngine.WorkflowInstance.initial(saga.workflow, key);
      runInstances.set(fx, instance);
      const exit = await runEffect(
        // The run's cause travels in its payload, where Saga.toLayer's handler reads it.
        Workflow.intoResult(execute({ ...decoded, key, [CAUSE]: cause }, key)).pipe(
          Effect.provideService(WorkflowEngine.WorkflowInstance, instance),
          Effect.provideService(WorkflowEngine.WorkflowEngine, run.engine),
          Effect.provideService(DurableClock.InMemoryThreshold, Duration.infinity),
          Effect.provideService(Clock.Clock, sagaClock(fx)),
        ) as Effect.Effect<any, never, never>,
        fx,
        run,
      );
      if (Exit.isFailure(exit)) throw Cause.squash(exit.cause);
      const result = exit.value;
      if (result._tag !== "Complete") notPorted("a saga run that suspends outside the runtime's waits");
      const done = result.exit as Exit.Exit<unknown, unknown>;
      if (Exit.isSuccess(done)) {
        const value = saga.definition.result ? codecOf(Schema.Struct(saga.definition.result)).encode(done.value) : undefined;
        return { ok: true, value };
      }
      // A defect wins over a failure, as in upstream's engine: a run that rejected and whose
      // compensation then died is a death.
      const death = done.cause.reasons.find(Cause.isDieReason);
      if (death !== undefined) throw death.defect;
      const error = Cause.findErrorOption(done.cause);
      if (Option.isSome(error)) return { ok: false, error: encodeInstance(error.value) };
      // Interrupted where it waited, its compensations run: the run ends interrupted.
      if (Cause.hasInterruptsOnly(done.cause)) return fx.interrupted();
      throw Cause.squash(done.cause);
    },
  }));
  return { sagaDefs };
};

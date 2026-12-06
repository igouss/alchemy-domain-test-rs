/**
 * Sagas: their clients, and per run a workflow engine whose waits are the runtime's, which the
 * run's Layer registers its workflows with.
 */
import * as Context from "effect/Context";
import * as Duration from "effect/Duration";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import { Workflow, WorkflowEngine } from "effect/workflow";
// Pure helpers of upstream's kernel: the id a ref names.
import { targetId } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
import { fxCall } from "../fx.ts";
import type { Built } from "../layer.ts";
import { dieNP } from "../notPorted.ts";
import type { Session } from "../session.ts";
import { codecOf, encodeSagaInput, tagOfRejection } from "../values.ts";

/** One run's workflow engine: the runtime performs its waits (sleeps, signals). */
export const workflowEngine = (registered: Built["registered"]) => {
  const clockDurations = new Map<string, number>();
  return WorkflowEngine.makeUnsafe({
    register: (workflow: any, execute: any) => Effect.sync(() => void registered.set(workflow._tag, execute)),
    execute: () => dieNP("WorkflowEngine.execute (a workflow run outside the model's sagas)"),
    poll: () => dieNP("WorkflowEngine.poll"),
    interrupt: () => dieNP("WorkflowEngine.interrupt (a run interrupted by its workflow, not its saga's Run.interrupt)"),
    interruptUnsafe: () => dieNP("WorkflowEngine.interruptUnsafe"),
    resume: () => dieNP("resuming a saga run"),
    activityExecute: (activity: any) =>
      Effect.gen(function* () {
        const instance: any = yield* WorkflowEngine.WorkflowInstance;
        const activityInstance = WorkflowEngine.WorkflowInstance.initial(instance.workflow, instance.executionId);
        return yield* activity.executeEncoded.pipe(Workflow.intoResult, Effect.provideService(WorkflowEngine.WorkflowInstance, activityInstance));
      }),
    // Effect's DurableDeferred.raceAll keeps the winner under a deferred named "raceAll/<name>",
    // which a replay reads back. The runtime never replays a run (it awaits each wait), so that
    // record is never there yet, and writing it has no reader.
    deferredResult: (deferred: any) =>
      Effect.gen(function* () {
        if (String(deferred.name).startsWith("raceAll/")) return Option.none();
        const ms = clockDurations.get(deferred.name);
        if (ms !== undefined) {
          yield* fxCall((fx) => fx.sleep(ms));
          return Option.some(Exit.void);
        }
        const value = yield* fxCall((fx) => fx.wait(deferred.name));
        return Option.some(Exit.succeed(value ?? null));
      }),
    deferredDone: (options: any) =>
      String(options?.deferredName ?? "").startsWith("raceAll/") ? Effect.void : dieNP("completing a DurableDeferred from inside the model (DurableDeferred.into / raceAll)"),
    scheduleClock: (_workflow: any, scheduleOptions: any) =>
      Effect.sync(() => void clockDurations.set(scheduleOptions.clock.deferred.name, Duration.toMillis(scheduleOptions.clock.duration))),
  } as any);
};
// A run's handle (upstream's Saga.Run) over the runtime's: fx.status, fx.result and fx.signal.
const sagaRun = (saga: any, key: unknown): any => {
  const id = targetId(key);
  const resultSchema = saga.definition.result ? Schema.Struct(saga.definition.result) : undefined;
  const decodeResult = (json: unknown) => (resultSchema ? codecOf(resultSchema).decode(json) : undefined);
  const decodeSagaRejection = (json: any) => {
    const cls = (saga.definition.rejects ?? []).find((r: any) => tagOfRejection(r) === json?._tag || (r.identifier ?? r.tag ?? r._tag) === json?._tag);
    return cls ? codecOf(cls).decode(json) : json;
  };
  const status = Effect.map(fxCall((fx) => fx.status(saga.sagaName, id)), (s: any) => {
    if (s._tag === "Completed") return { _tag: "Completed", result: decodeResult(s.result) };
    if (s._tag === "Rejected") return { _tag: "Rejected", rejection: decodeSagaRejection(s.rejection) };
    if (s._tag === "Died") return { _tag: "Died", defect: s.defect };
    return { _tag: s._tag };
  });
  const result = Effect.flatMap(fxCall((fx) => fx.result(saga.sagaName, id)), (answer: any) =>
    answer.ok ? Effect.succeed(decodeResult(answer.value)) : Effect.fail(decodeSagaRejection(answer.error)),
  );
  const signal = (deferred: any, value: unknown) =>
    Effect.asVoid(fxCall((fx) => fx.signal(saga.sagaName, id, deferred.name, codecOf(deferred.successSchema).encode(value) ?? null)));
  const interrupt = Effect.asVoid(fxCall((fx) => fx.interrupt(saga.sagaName, id)));
  return { executionId: id, status, result, signal, interrupt };
};

/** Each saga's client: start a run, or get one's handle. */
export const hostSagas = (session: Session) => {
  const { model } = session;
  for (const saga of model.sagas) {
    session.hostContext = Context.add(session.hostContext, saga, {
      start: (key: unknown, input: unknown) =>
        Effect.gen(function* () {
          const encoded = yield* Effect.try({ try: () => encodeSagaInput(saga, input), catch: (e) => e }).pipe(Effect.orDie);
          yield* fxCall((fx) => fx.start(saga.sagaName, targetId(key), encoded));
          return sagaRun(saga, key);
        }),
      get: (key: unknown) => sagaRun(saga, key),
    });
  }
};

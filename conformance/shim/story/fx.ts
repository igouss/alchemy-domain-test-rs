/** The wasm Fx a policy or saga task acts through, and the requests a handler makes on it. */
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as References from "effect/References";
import * as Tracer from "effect/Tracer";
import { dieNP } from "./notPorted.ts";
import { RegisterSpan } from "./telemetry.ts";
import type { Fx } from "./wasm.ts";

/** The wasm Fx of the policy or saga task an Effect runs in. */
export const CurrentFx = Context.Reference<Fx | undefined>("conformance/CurrentFx", { defaultValue: () => undefined });
const fxNow = Effect.flatMap(Effect.gen(function* () {
  return yield* CurrentFx;
}), (fx) =>
  fx === undefined ? dieNP("an aggregate, view, saga or external client used outside a policy or saga run") : Effect.succeed(fx),
);
/**
 * How many requests a handler made while another of its requests was still in flight. The
 * binding performs one handler's requests one at a time (wasm/README.md), so a race or a
 * Promise.all-style fan-out is serialized; the trace records this as evidence for a failure.
 */
export const overlaps = { count: 0 };
const inFlight = new WeakMap<object, number>();
export const request = <A>(fx: Fx, f: (fx: Fx) => Promise<A>): Promise<A> => {
  const n = inFlight.get(fx) ?? 0;
  if (n > 0) overlaps.count++;
  inFlight.set(fx, n + 1);
  return f(fx).finally(() => inFlight.set(fx, (inFlight.get(fx) ?? 1) - 1));
};
/**
 * The span a handler opened of its own inside the one the runtime runs it in (`Effect.withSpan`
 * around a client's call), or a saga run's span the run's Layer opened (Saga.ts observeRun), if it
 * asks for an effect in one: registered with the story's telemetry, so that what it sends, calls
 * or starts is that span's child (or links to it). With tracing off, there is none.
 */
const hostSpan = (fx: Fx) =>
  Effect.gen(function* () {
    const register = yield* RegisterSpan;
    if (register === undefined || !(yield* References.TracerEnabled)) return undefined;
    const current = yield* Effect.serviceOption(Tracer.ParentSpan);
    if (Option.isNone(current)) return undefined;
    const span = current.value;
    const engine = fx.span as { spanId: string } | undefined;
    if (span._tag !== "Span" || Context.get(span.annotations, Tracer.DisablePropagation) || span.spanId === engine?.spanId) return undefined;
    return register(span);
  });
/**
 * Each saga run's workflow instance, by the Fx its run acts through: an interruption marks it, as
 * upstream's engine marks an interrupted execution's instance (InMemoryWorkflows.ts), so the
 * workflow ends interrupted, its compensations run, rather than suspending.
 */
export const runInstances = new WeakMap<Fx, { interrupted: boolean; suspended: boolean }>();
/** Whether a request rejected because its saga run (or the run it waits for) was interrupted. */
const isInterrupt = (error: unknown) => (error as { code?: unknown } | null)?.code === "INTERRUPTED";
/**
 * A request's answer as an Effect: an interruption interrupts it where it waits, as upstream's
 * engine interrupts a run where it waits; anything else it rejects with is a defect.
 */
export const fxAwait = <A>(fx: Fx, f: (fx: Fx) => Promise<A>): Effect.Effect<A> =>
  Effect.flatMap(
    Effect.promise(() => request(fx, f).then((value) => ({ value }), (error) => (isInterrupt(error) ? undefined : Promise.reject(error)))),
    (answered) => {
      if (answered !== undefined) return Effect.succeed(answered.value);
      const instance = runInstances.get(fx);
      if (instance !== undefined) {
        instance.interrupted = true;
        instance.suspended = false;
      }
      return Effect.interrupt;
    },
  );
export const fxCall = <A>(f: (fx: Fx) => Promise<A>): Effect.Effect<A> =>
  Effect.flatMap(fxNow, (fx) =>
    Effect.flatMap(hostSpan(fx), (host) => fxAwait(fx, (fx) => f(host === undefined ? fx : fx.within(host)))),
  );

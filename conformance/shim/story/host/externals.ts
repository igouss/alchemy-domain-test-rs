/** External systems: stubbed ones from options.stub, real ones from the story's own context. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
// Not exported from the package's entry: the defect upstream's external-system client dies with.
import { ExternalSystemSchemaError } from "../../../node_modules/@alchemy.run/domain/lib/ExternalSystem.js";
import { fxCall } from "../fx.ts";
import type { Session } from "../session.ts";
import type { SpanContextJson } from "../telemetry.ts";
import { codecOf, encodeInstance, normalize } from "../values.ts";

/**
 * The clients of the model's external systems, added to the story's services, and the adapters
 * the binding calls a real one through. Real systems are what the test provides around the story.
 */
export const hostExternals = (session: Session) => {
  const { outer, stubbed, runEffect, telemetry } = session;
  const real = new Map<string, Record<string, (args: unknown) => Effect.Effect<unknown, unknown, unknown>>>();
  for (const [key, service] of (outer as any).mapUnsafe as Map<string, any>) {
    const prefix = "alchemy/Domain/ExternalSystem/";
    if (key.startsWith(prefix) && !stubbed.has(key.slice(prefix.length))) real.set(key.slice(prefix.length), service);
  }
  // The exits real calls ended with, by call, so a policy gets the adapter's own
  // values (class instances) back rather than their JSON.
  const realExits = new Map<string, Array<Exit.Exit<unknown, unknown>>>();
  const callKey = (system: string, op: string, args: unknown) => system + "." + op + ":" + JSON.stringify(args);
  const systemClient = (system: string, ops: ReadonlyArray<string>, decodeAnswer: (op: string, args: unknown, answer: any) => Effect.Effect<unknown, unknown>) =>
    Object.fromEntries(
      ops.map((op) => [
        op,
        (args: unknown) =>
          Effect.gen(function* () {
            const encodedArgs = normalize(args);
            const answer = yield* fxCall((fx) => fx.call(system, op, encodedArgs));
            return yield* decodeAnswer(op, encodedArgs, answer);
          }),
      ]),
    );
  const externals: Array<{ system: string; operations: Array<string> }> = [];
  for (const [name, system] of stubbed) {
    const ops = Object.keys(system.ops);
    externals.push({ system: name, operations: ops });
    session.hostContext = Context.add(
      session.hostContext,
      system,
      systemClient(name, ops, (op, _args, answer) => {
        const spec = system.ops[op];
        // A value the operation's schema rejects is upstream's client's defect (ExternalSystem.ts makeCheck).
        const checked = (part: "success" | "error", schema: any, json: unknown) =>
          Effect.try({
            try: () => codecOf(schema).decode(json),
            catch: (e: any) =>
              new ExternalSystemSchemaError({
                system: name,
                op,
                part,
                message: name + "." + op + " " + (part === "success" ? "returned a value its success schema rejects" : "failed with an error its error schema rejects") + "\n" + String(e?.message ?? e),
              } as any),
          }).pipe(Effect.orDie);
        if (answer.ok) {
          const schema = spec.success === undefined ? Schema.Void : "ast" in spec.success ? spec.success : Schema.Struct(spec.success);
          return checked("success", schema, answer.value ?? null);
        }
        const errorSchema = spec.error === undefined ? Schema.Never : Array.isArray(spec.error) ? Schema.Union(spec.error) : spec.error;
        return Effect.flatMap(checked("error", errorSchema, answer.error), Effect.fail);
      }),
    );
  }
  for (const [name, impl] of real) {
    const ops = Object.keys(impl);
    externals.push({ system: name, operations: ops });
    session.hostContext = Context.add(
      session.hostContext,
      Context.Service<any, any>("alchemy/Domain/ExternalSystem/" + name),
      systemClient(name, ops, (op, args, answer) =>
        Effect.suspend(() => {
          const exit = realExits.get(callKey(name, op, args))?.shift();
          if (exit === undefined) return answer.ok ? Effect.succeed(answer.value) : Effect.fail(answer.error);
          return exit;
        }),
      ),
    );
  }
  // Upstream's ExternalSystem Layer traces and counts each call around it (ExternalSystem.ts
  // observeOps): each adapter observes its calls, run in the span of the task making the call.
  type Adapter = { observesCalls: true; call: (args: unknown, span: SpanContextJson | undefined) => Promise<unknown> };
  const adapters: Record<string, Record<string, Adapter>> = {};
  for (const [name, impl] of real) {
    adapters[name] = Object.fromEntries(
      Object.entries(impl).map(([op, call]): [string, Adapter] => [
        op,
        {
          observesCalls: true,
          call: async (args, span) => {
            const exit = await runEffect(telemetry.inSpan(span)(Effect.suspend(() => call(args))));
            if (Exit.isSuccess(exit)) {
              const list = realExits.get(callKey(name, op, args)) ?? [];
              list.push(exit);
              realExits.set(callKey(name, op, args), list);
              return { ok: true, value: normalize(exit.value) };
            }
            const error = Cause.findErrorOption(exit.cause);
            if (Option.isNone(error)) throw Cause.squash(exit.cause);
            const list = realExits.get(callKey(name, op, args)) ?? [];
            list.push(exit);
            realExits.set(callKey(name, op, args), list);
            const e: any = error.value;
            let json: unknown;
            try {
              json = e !== null && typeof e === "object" && "_tag" in e ? encodeInstance(e) : normalize(e);
            } catch {
              json = normalize(e);
            }
            return { ok: false, error: json };
          },
        },
      ]),
    );
  }
  return { externals, adapters };
};

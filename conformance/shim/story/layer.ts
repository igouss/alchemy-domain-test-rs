/**
 * The story's Layer on the host's services: the policies' handlers, the sagas' workflows.
 * Upstream builds it per order (Story.ts): each run of the model the runtime explores
 * gets its own build, so no order sees what another's handlers hold.
 */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Layer from "effect/Layer";
import * as Scope from "effect/Scope";
import { WorkflowEngine } from "effect/workflow";
// Pure helpers of upstream's kernel: how an effect is run at once.
import { runInstantly } from "../../node_modules/@alchemy.run/domain/lib/internal.js";
import { workflowEngine } from "./host/sagas.ts";
import { notPorted } from "./notPorted.ts";
import type { Session } from "./session.ts";

/** One run's handlers: the story's Layer as one build made them, on that run's workflow engine. */
export interface Built {
  readonly implementations: Context.Context<unknown>;
  /** What the run's handlers run under: the story's services and the run's engine. */
  readonly context: Context.Context<unknown>;
  readonly engine: unknown;
  /** The workflows the run's Layer registered with its engine, by tag. */
  readonly registered: Map<string, (payload: unknown, executionId: string) => Effect.Effect<unknown, unknown, unknown>>;
  readonly scope: Scope.Closeable;
}

/** What the run's Layer implements `block` with; a Layer that does not fails the run, naming `what` it lacks. */
export const implementationOf = <A>(run: Built, block: any, what: string): A => {
  const found = Context.getOrUndefined(run.implementations, block) as A | undefined;
  if (found === undefined) throw new Error("the story's layer does not implement the " + what);
  return found;
};

/** `build` and `release` for the binding: one build of the story's Layer per run. */
export const storyLayer = (session: Session) => {
  const { options, outer } = session;
  const userLayer = (options.layer ?? Layer.empty) as Layer.Layer<unknown, unknown, unknown>;
  const buildRun = (): Built => {
    const registered: Built["registered"] = new Map();
    const engine = workflowEngine(registered);
    const context = Context.add(Context.merge(outer, session.hostContext), WorkflowEngine.WorkflowEngine, engine);
    const scope = Scope.makeUnsafe();
    const exit = runInstantly(Layer.buildWithScope(userLayer, scope).pipe(Effect.provideContext(context)));
    if (exit === undefined || Exit.isFailure(exit)) {
      runInstantly(Scope.close(scope, Exit.void));
      if (exit === undefined) notPorted("a story Layer that builds asynchronously");
      throw Cause.squash(exit!.cause);
    }
    return { implementations: exit.value as Context.Context<unknown>, context, engine, registered, scope };
  };
  const releaseRun = (run: Built) => {
    const exit = runInstantly(Scope.close(run.scope, Exit.void));
    if (exit === undefined) notPorted("a story Layer whose finalizer waits on something asynchronous");
    if (Exit.isFailure(exit!)) throw Cause.squash(exit!.cause);
  };
  return { buildRun, releaseRun };
};

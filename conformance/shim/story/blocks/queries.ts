/** The model's queries, for the binding. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";
// Pure helpers of upstream's kernel: how an effect is run at once.
import { runInstantly } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
import type { Built } from "../layer.ts";
import { notPorted } from "../notPorted.ts";
import type { Session } from "../session.ts";
import { codecOf, encodeInstance, queryInputCodec } from "../values.ts";

export const queries = (session: Session) => {
  const { model, time, servicesOf, telemetry } = session;
  // Queries: the handler runs at once (an asynchronous one is not ported) under the services
  // the story provided, reading views and aggregates as the binding hands them over.
  const queryDefs = model.queries.map((query: any) => {
    const def = query.definition;
    const name = query.queryName;
    return {
      name,
      // What it waits for, by kind and name: the binding checks the model holds each.
      waitsFor: (def.waitsFor ?? []).map((read: any) =>
        read.kind === "Projection" ? { projection: read.projectionName } : read.kind === "View" ? { view: read.viewName } : { stream: read.streamName },
      ),
      // Upstream's `paged` is the query's declaration; its `take` is an option of the
      // implementation, read from the Layer each run builds.
      ...(def.paged ? { paged: true, take: (run: Built) => (Context.getOrUndefined(run.implementations, query) as any)?.options?.take } : {}),
      handle: (inputJson: unknown, page: any, cx: any, run: Built) => {
        const implementation = Context.getOrUndefined(run.implementations, query) as { handle: (input: unknown, page: unknown) => Effect.Effect<unknown, unknown> } | undefined;
        if (implementation === undefined) throw new Error("the story's layer does not implement the query " + name);
        time.now = Math.max(time.now, cx.now ?? time.now);
        const input = queryInputCodec(query).decode(inputJson);
        session.queryReading = { views: cx.views, states: cx.states, open: cx.open };
        let exit: Exit.Exit<unknown, unknown> | undefined;
        try {
          exit = runInstantly(
            // In the query span the runtime runs the handler in: what it annotates lands there.
            telemetry
              .inSpan(cx.span)(implementation.handle(input, page === undefined ? undefined : { after: page.after, take: page.take }))
              .pipe(Effect.provideContext(Context.merge(run.context, servicesOf(cx.services)))),
          );
        } finally {
          session.queryReading = undefined;
        }
        if (exit === undefined) notPorted("a query handler that waits on something asynchronous");
        if (Exit.isSuccess(exit!)) return { ok: true, value: codecOf(query.rpc.successSchema).encode(exit!.value) };
        const error = Cause.findErrorOption(exit!.cause);
        if (Option.isSome(error)) return { ok: false, error: encodeInstance(error.value) };
        throw Cause.squash(exit!.cause);
      },
    };
  });
  return { queryDefs };
};

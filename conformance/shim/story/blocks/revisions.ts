/** The model's rewrites and compactions, for the binding. */
import * as Cause from "effect/Cause";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
// Pure helpers of upstream's kernel: how an effect is run at once.
import { runInstantly } from "../../../node_modules/@alchemy.run/domain/lib/internal.js";
import type { Built } from "../layer.ts";
import { notPorted } from "../notPorted.ts";
import type { Session } from "../session.ts";
import { codecOf, decodeEnvelope, encodeInstance } from "../values.ts";

export const revisions = (session: Session) => {
  const { model, decodeState, decodeEvent } = session;
  // Rewrites: upstream's handler for each event tag, on the rewrite's own input.
  const rewriteDefs = model.rewrites.map((rewrite: any) => {
    const def = rewrite.definition;
    const aggregate = def.of;
    return {
      name: rewrite.rewriteName,
      aggregate: aggregate.aggregateName,
      ...(def.delete ? { delete: true } : {}),
      ...(def.events === undefined
        ? {}
        : {
            // The binding hands `events` only the tags it has a handler for.
            changes: Object.keys(def.events),
            events: (json: any, inputJson: unknown, env: any) => {
              const event = decodeEvent(json);
              const input = codecOf(rewrite).decode(inputJson);
              const next = def.events[json._tag](event, input, decodeEnvelope(env));
              return next === null ? null : encodeInstance(next);
            },
          }),
    };
  });
  // Compactions: upstream's rollup, and the handler the story's Layer gives it.
  const compactionDefs = model.compactions.map((compaction: any) => {
    const aggregate = compaction.definition.of;
    return {
      name: compaction.compactionName,
      aggregate: aggregate.aggregateName,
      rollup: (stateJson: unknown, ctx: any) =>
        compaction.definition.rollup(decodeState(aggregate, stateJson), { id: ctx.id, version: ctx.version }).map(encodeInstance),
      archive: (batch: any, run: Built) => {
        const implementation = Context.getOrUndefined(run.implementations, compaction) as { handle: (batch: unknown) => Effect.Effect<void> } | undefined;
        if (implementation === undefined) throw new Error("the story's layer does not implement the compaction " + compaction.compactionName);
        const events = batch.events.map((e: any) => ({
          event: decodeEvent(e.event),
          envelope: decodeEnvelope(e.envelope),
        }));
        const exit = runInstantly(
          implementation.handle({ id: batch.id, stream: batch.stream, events }).pipe(Effect.provideContext(run.context)),
        );
        if (exit === undefined) notPorted("a compaction handler that waits on something asynchronous");
        if (Exit.isFailure(exit!)) throw Cause.squash(exit!.cause);
      },
    };
  });
  return { rewriteDefs, compactionDefs };
};

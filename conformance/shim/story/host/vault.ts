/** The story's vault, as the model's code calls it. */
import * as Domain from "@alchemy.run/domain";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import { fxCall } from "../fx.ts";
import type { Session } from "../session.ts";
import { codecOf } from "../values.ts";

// The story's vault is the runtime's (upstream's VaultTest): what a command carries is sealed as it
// arrives (upstream's settle), and what a query or a saga opens and `Story.shred` shreds live there.
export const hostVault = (session: Session) => {
  const schemaMismatch = (subject: string) => () => Domain.VaultError.make({ subject, reason: "the value does not match its schema" });
  const opened = (sealed: any, subject: string) => (answer: any) =>
    !answer.ok
      ? Effect.fail(Domain.VaultError.make({ subject: answer.error.subject, reason: answer.error.reason }))
      : answer.value === null
        ? Effect.succeed(Option.none())
        : Effect.map(Effect.try({ try: () => codecOf(sealed.value).decode(answer.value.value), catch: schemaMismatch(subject) }), Option.some);
  session.hostContext = Context.add(session.hostContext, Domain.Vault, {
    seal: (sealed: any, subject: string, value: unknown) =>
      Effect.flatMap(Effect.try({ try: () => codecOf(sealed.value).encode(value), catch: schemaMismatch(subject) }), (json) =>
        fxCall((fx) => fx.seal(subject, json)),
      ),
    open: (sealed: any, value: any) =>
      Effect.flatMap(
        Effect.suspend(() => (session.queryReading !== undefined ? Effect.sync(() => session.queryReading!.open(value)) : fxCall((fx) => fx.open(value)))),
        opened(sealed, value.subject),
      ),
    shred: (subject: string) => Effect.asVoid(fxCall((fx) => fx.shred(subject))),
    // Upstream's Vault.settle (internal): a value still plain sealed as the runtime seals what a
    // command carries; one already sealed as it is.
    settle: (sealed: unknown) => fxCall((fx) => fx.settle(sealed)),
  } as any);
};

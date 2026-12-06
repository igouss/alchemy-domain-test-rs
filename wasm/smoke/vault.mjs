// Sealed values: sealed as they arrive, opened where served, shredded keys, and plain values never
// stored.
import assert from "node:assert/strict";
import { defineModel, runStory } from "../pkg/alchemy_domain_test_wasm.js";
import { check } from "./harness.mjs";

export const run = async () => {
  await check("a command's plain value is sealed as it arrives, opens where it is served, and stops opening once its key is shredded", async () => {
    const seen = [];
    const people = defineModel({
      name: "People",
      aggregates: [
        {
          name: "Contact",
          initial: { address: null },
          commands: ["SetAddress", "Forget"],
          keyOf: (command) => command.id,
          decide: { SetAddress: (_, { address }) => [{ _tag: "AddressSet", address }], Forget: () => [{ _tag: "Forgotten" }] },
          evolve: { AddressSet: (_, event) => ({ address: event.address }), Forgotten: (state) => state },
        },
      ],
      policies: [
        {
          name: "Forgetting",
          from: "Contact",
          on: ["Forgotten"],
          react: async ({ id }, fx) => {
            const { address } = await fx.state("Contact", id);
            seen.push(await fx.open(address));
            await fx.shred(id);
            seen.push(await fx.open(address), await fx.seal(id, ["a", "note"]), await fx.open({ subject: id, box: "v1.elsewhere" }));
            seen.push(await fx.settle({ note: { subject: id, box: 'plain."b"' }, kept: { subject: id, box: 'clear."c"' }, n: 1 }));
          },
        },
      ],
      queries: [{ name: "Address", handle: ({ id }, page, cx) => ({ ok: true, value: cx.open(cx.states.Contact[id].address) }) }],
    });
    const plain = { subject: "c-1", box: 'plain."1 Main St"' };
    const sealed = { subject: "c-1", box: 'clear."1 Main St"' };
    const { failure } = await runStory(people, {}, [
      { _tag: "When", command: { _tag: "SetAddress", id: "c-1", address: plain } },
      { _tag: "Then", aggregate: "Contact", id: "c-1", events: [{ _tag: "AddressSet", address: sealed }] },
      { _tag: "Query", query: "Address", input: { id: "c-1" }, check: (answer) => assert.deepEqual(answer, { ok: true, value: { value: "1 Main St" } }) },
      { _tag: "Shred", subject: "c-1" },
      { _tag: "State", aggregate: "Contact", id: "c-1", partial: { address: sealed } },
      { _tag: "Query", query: "Address", input: { id: "c-1" }, check: (answer) => assert.deepEqual(answer, { ok: true, value: null }) },
    ]);
    assert.equal(failure, undefined);
    const forgotten = await runStory(people, {}, [
      { _tag: "Given", aggregate: "Contact", id: "c-2", events: [{ _tag: "AddressSet", address: { subject: "c-2", box: 'clear."2 Side St"' } }] },
      { _tag: "When", command: { _tag: "Forget", id: "c-2" } },
      { _tag: "Then", aggregate: "Contact", id: "c-2", events: [{ _tag: "Forgotten" }] },
    ]);
    assert.equal(forgotten.failure, undefined);
    assert.deepEqual(seen, [
      { ok: true, value: { value: "2 Side St" } },
      { ok: true, value: null },
      { subject: "c-2", box: 'clear.["a","note"]' },
      { ok: false, error: { _tag: "VaultError", subject: "c-2", reason: "the box was not sealed by the test vault" } },
      { note: { subject: "c-2", box: 'clear."b"' }, kept: { subject: "c-2", box: 'clear."c"' }, n: 1 },
    ]);
  });

  await check("an event that holds a plain value made outside a command is never stored (upstream's Unsealed)", async () => {
    const plain = { subject: "c-1", box: 'plain."1 Main St"' };
    const leaky = defineModel({
      name: "Leaky",
      aggregates: [
        {
          name: "Contact",
          initial: { address: null },
          commands: ["SetAddress", "Leak"],
          keyOf: (command) => command.id,
          decide: {
            SetAddress: (_, { addresses }) => [{ _tag: "AddressSet", addresses }],
            Leak: () => [{ _tag: "AddressSet", addresses: [{ at: "home", address: plain }] }],
          },
          evolve: { AddressSet: (_, event) => ({ address: event.addresses }) },
        },
      ],
    });
    const never = "AddressSet holds a value for c-1 that was never sealed: seal it with the Vault, or send it in a command";
    // A command's plain value, nested anywhere in it, is sealed as it arrives.
    const sent = await runStory(leaky, {}, [
      { _tag: "When", command: { _tag: "SetAddress", id: "c-1", addresses: [{ at: "home", address: plain }] } },
      { _tag: "Then", aggregate: "Contact", id: "c-1", events: [{ _tag: "AddressSet", addresses: [{ at: "home", address: { subject: "c-1", box: 'clear."1 Main St"' } }] }] },
    ]);
    assert.deepEqual(sent, { ok: true });
    const leaked = await runStory(leaky, {}, [{ _tag: "When", command: { _tag: "Leak", id: "c-1" } }]);
    assert.equal(leaked.failure.reason, `When: Unsealed: ${never}`);
    const given = await runStory(leaky, {}, [
      { _tag: "Given", aggregate: "Contact", id: "c-1", events: [{ _tag: "AddressSet", addresses: [{ at: "home", address: plain }] }] },
    ]);
    assert.equal(given.failure.reason, `Given: Unsealed: ${never}`);
  });
};

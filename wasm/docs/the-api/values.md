Up: [wasm/docs/the-api.md](../the-api.md)

### Values

Every value that crosses into the runtime (states, events, commands, rejections, replies, call arguments
and answers, saga inputs and results, signal values, services) is **JSON data**. The runtime keeps its
JSON text (`JSON.stringify`), so:

- A callback always gets a fresh copy (`JSON.parse`): mutating it changes nothing the runtime keeps.
  Class instances arrive as plain objects, `Date`s as strings, `undefined` fields are gone. A shim that
  needs decoded values (Schema classes, `DateTime`) encodes what it hands over and decodes what it gets,
  as upstream's runtime encodes events and states.
- `undefined` is kept as `undefined` (a reply of a command with none, a saga's result). A value
  `JSON.stringify` refuses (a `BigInt`, a cycle) fails where it is handed over; a function or a symbol too.
- **Equality** is equality of the JSON text, which is what upstream does (`show(a) === show(b)` on encoded
  values). Like upstream's, it sees key order: encode both sides the same way.
- **How a value is shown** in reports: as upstream shows it. On a failure's `expected`/`actual` lines it is
  its JSON (upstream's `show`): `{"_tag":"Incremented","by":3,"total":5}`. In the step list it is upstream's
  `brief`: `Incremented { by: 3, total: 5 }`, strings quoted and clipped, nested values elided. A value's
  tag (`Message::tag`) is its `_tag` (`undefined` without one, as upstream writes it), so the report's "events
  so far" lists `_tag`s.
- **Redacted values**: a part of a value written `{"~redacted": value}` is compared by its value but shown
  as `<redacted>` everywhere (a shim marks upstream's `Redacted` values so).

A command is an object with a string `_tag`, its name. Its aggregate is the one whose `commands` lists
that name, and its instance is that aggregate's `keyOf(command)`.


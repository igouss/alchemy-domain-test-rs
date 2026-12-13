Up: [The API](../the-api.md)

### `Fx`: what policies and sagas act through

Every method returns a promise, and mirrors a step of upstream's clients: it answers as the library's `Effects`
does, and its doc comment, in the package's `.d.ts`, says with what. The runtime performs the requests a handler
made together, in the order made, each inside the task's own turn
([Async handlers](../how-the-hard-problems-are-solved.md#async-handlers-and-orders-that-javascript-timing-cannot-change)):
`Promise.all` over two `fx.call`s leaves both calls pending for the story to answer, in any order.

`fx.span` is the context of the span the handler runs in, and `fx.within(span)` an `Fx` whose requests are made in
a span the handler opened inside it (see [Telemetry](telemetry.md)).

A request of the wrong shape, or naming what the model does not have, rejects with `INVALID`, for the handler to
catch or let end the task. A command nothing in the model decides, and a rewrite or compaction the model does not
list, are defects: the task dies, as upstream's does.

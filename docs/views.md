Up: [README.md](../README.md)

## Views

A view folds events into state per key. It lists its sources on its type, as a policy does: aggregates, or other
views' emitted events (`Emitted<V>`), so views can be built over views (a cycle is a `DefinitionError`). It
implements `Folds<S>` for each source it lists, and is registered once, `.view(LargeMovements)`.

```rust
// Left out: `state = ()` (it keeps none), `event = Never` (it emits none), and who reads it (see "Who reads a view").
#[derive(Debug, View)]
#[view(state = Movements, event = MovementEvent, sources(Account))]
pub struct LargeMovements;

impl Folds<Account> for LargeMovements {
    fn fold(mut state: Movements, fold: &Fold<'_, Account>) -> Movements { .. }
    fn emit(fold: &Fold<'_, Account>, before: &Movements, after: &Movements) -> Vec<MovementEvent> { .. }
}

Model::builder("Bank")
    .aggregate(Account)
    .view(LargeMovements)
    .view(RepeatedMovements) // #[view(.., sources(Emitted<LargeMovements>))]
    .policy(|_| MovementReview) // yours: impl Reacts<Emitted<LargeMovements>> (tests/bank/views.rs has one)
```

- `keys` sends an event to keys other than its source's id (it gets the source's state too, so a view over a
  view can key by it), each optionally through a named route (`To::route("sender", from)`); `fold.route` says
  which. Every route shares the view's one key space.
- `Fold` carries the key, route, source, event, the source's state after it (a view's, or `()` for an
  aggregate), and the event's `envelope`: its sequence number and time, and the `command_id` and
  `correlation_id` of the command that recorded it. A view with `State = ()` keeps no state of its own.
- `emit` returns the events the view emits for one fold, given the key's state before and after. Each is
  delivered, with the view's state, to the views and policies over `Emitted<V>` (`Trigger::state`), and recorded
  per key for the `emitted` steps (`World::emitted`). A view emits only its `Event` type: the type is its
  declaration. A model defined at run time declares its tags with `ViewSpec::events`, and an event it does not
  declare fails the story.
- History (`given`) reaches views, and what they emit reaches other views, never policies.

### Who reads a view

A view that says who reads it declares the request context a client's read is sent with and what refuses one
(`#[view(.., context = CurrentActor, rejection = NotOwner)]`), and the model takes it with its validator,
`.view(AccountSummary.validated_by(|_| AccountSummary))` (upstream's `View.toLayer(validate)`); `.view` takes a
view alone only when it declares neither, so a guarded view without its validator does not compile (a model
defined at run time is refused with `UnvalidatedRead`). The validator implements `read::ValidatesView<V>`: it judges each read
from who reads (`read.context()`), how (`read.mode()`), the key and the key's state, or `None` before any event
reached it:

```rust
impl ValidatesView<AccountSummary> for AccountSummary {
    fn validate(&self, read: &ReadRequest<'_, CurrentActor>, summary: Option<&Summary>) -> Result<(), NotOwner> {
        must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
    }
}
```

A client's read is judged, in a `Domain.validate` span: `Host::view_as(V, key, &caller)` and a story's
`read(V, key, expected)`, `read_none(V, key)` (no event reached the key) and `read_rejected(V, key)`; a read sent
without the context the view declares dies, naming it. A read from inside the model is not (`Host::view`,
`Effects::view`, a rule's `World`, a story's `view` and `emitted` steps), as upstream judges only a read through an
Api. A stream says who reads it the same way, `#[stream(.., context = CurrentActor, rejection = NotOwner)]`, with
`.stream(St.validated_by(make))` and `read::ValidatesStream<St>`, judged on the key's latest entry.


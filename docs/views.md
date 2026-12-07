Up: [README.md](../README.md)

## Views

A view folds events into state per key. It lists its sources on its type, as a policy does: aggregates, or other
views' emitted events (`Emitted<V>`), so views can be built over views (a cycle is a `DefinitionError`). It
implements `Folds<S>` for each source it lists, and is registered once, `.view(LargeMovements)`.

```rust
impl View for LargeMovements {
    const NAME: &'static str = "LargeMovements";
    type State = Movements;
    type Event = MovementEvent; // `Never` for a view that emits nothing
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for LargeMovements {
    fn fold(mut state: Movements, fold: &Fold<'_, Account>) -> Movements { .. }
    fn emit(fold: &Fold<'_, Account>, before: &Movements, after: &Movements) -> Vec<MovementEvent> { .. }
}

Model::builder("Bank")
    .aggregate(Account)
    .view(LargeMovements)
    .view(RepeatedMovements) // sources.from::<Emitted<LargeMovements>>()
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


Up: [README.md](../README.md)

## Views

A view folds events into state per key. It lists its sources on its type, as a policy does: aggregates, or other
views' emitted events (`Emitted<V>`), so views can be built over views (a cycle is a `DefinitionError`). <!-- test: tests/bank/views.rs::views_must_fold_views_of_the_model_and_no_cycle --> It
implements `Folds<S>` for each source it lists, and is registered once, `.view(LargeMovements)`.

```rust
# use alchemy_domain_test::prelude::*;
# use bank_domain::{Account, AccountEvent, Cents, LARGE, MovementEvent, Movements, RepeatEvent};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# fn large(event: &AccountEvent) -> Option<Cents> {
#     match event {
#         AccountEvent::MoneyDeposited { amount, .. } | AccountEvent::MoneyWithdrawn { amount, .. } if *amount >= LARGE => {
#             Some(*amount)
#         }
#         _ => None,
#     }
# }
# #[derive(Debug, View)]
# #[view(event = RepeatEvent, sources(Emitted<LargeMovements>))]
# pub struct RepeatedMovements;
# impl Folds<Emitted<LargeMovements>> for RepeatedMovements {
#     fn emit(fold: &Fold<'_, Emitted<LargeMovements>>, (): &(), (): &()) -> Vec<RepeatEvent> {
#         let count = fold.state.large;
#         if count >= 2 { vec![RepeatEvent::RepeatedLargeMovements { count }] } else { vec![] }
#     }
# }
# #[derive(Policy)]
# #[policy(sources(Emitted<LargeMovements>))]
# struct MovementReview;
# impl Reacts<Emitted<LargeMovements>> for MovementReview {
#     fn reacts_to(_: &MovementEvent) -> bool {
#         false
#     }
#     async fn react(&self, _: Effects, _: Trigger<Emitted<LargeMovements>>) {}
# }
// Left out: `state = ()` (it keeps none), `event = Never` (it emits none), and who reads it (see "Who reads a view").
#[derive(Debug, View)]
#[view(state = Movements, event = MovementEvent, sources(Account))]
pub struct LargeMovements;

impl Folds<Account> for LargeMovements {
    fn fold(mut state: Movements, fold: &Fold<'_, Account>) -> Movements {
        if large(fold.event).is_some() {
            state.large += 1;
        }
        state
    }
    fn emit(fold: &Fold<'_, Account>, _before: &Movements, _after: &Movements) -> Vec<MovementEvent> {
        large(fold.event).map(|amount| MovementEvent::LargeMovement { amount }).into_iter().collect()
    }
}

let bank = Model::builder("Bank")
    .aggregate(Account)
    .view(LargeMovements)
    .view(RepeatedMovements) // #[view(.., sources(Emitted<LargeMovements>))]
    .policy(|_| MovementReview) // yours: impl Reacts<Emitted<LargeMovements>> (tests/bank/views.rs has one)
    .build()?;
# let deposit = |amount: i64, after: i64| AccountEvent::MoneyDeposited { amount: Cents::new(amount as u32), balance_after: Int::new(after) };
# let opened = AccountEvent::AccountOpened { customer_id: Str::new("sam"), owner: Str::new("sam"), tax_id: Redacted::new(Str::new("tax-sam")) };
# Story::new()
#     .given(&Account::at("a-1"), [opened, deposit(1000, 1000), deposit(5, 1005), deposit(2000, 3005)])
#     .view(LargeMovements, "a-1", Movements { large: 2 })
#     .emitted(LargeMovements, "a-1", [MovementEvent::LargeMovement { amount: Cents::new(1000) }, MovementEvent::LargeMovement { amount: Cents::new(2000) }])
#     .emitted(RepeatedMovements, "a-1", [RepeatEvent::RepeatedLargeMovements { count: 2 }])
#     .check_on(&InMemory::new(bank));
# Ok(())
# }
```

- `keys` sends an event to keys other than its source's id (it gets the source's state too, so a view over a
  view can key by it), each optionally through a named route (`To::route("sender", from)`); `fold.route` says
  which. Every route shares the view's one key space. <!-- test: tests/bank/views.rs::routes_share_one_key_space -->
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
defined at run time is refused with `UnvalidatedRead`). <!-- test: tests/platform/dynamic/checks.rs::a_view_or_a_stream_that_guards_its_reads_needs_its_validator --> The validator implements `read::ValidatesView<V>`: it judges each read
from who reads (`read.context()`), how (`read.mode()`), the key and the key's state, or `None` before any event
reached it:

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::read::{ReadRequest, ValidatesView};
# use bank_domain::{Account, AccountEvent, CurrentActor, NotOwner, Summary, must_own};
# #[derive(Debug, View)]
# #[view(state = Summary, event = AccountEvent, sources(Account), context = CurrentActor, rejection = NotOwner)]
# pub struct AccountSummary;
# impl Folds<Account> for AccountSummary {
#     fn fold(mut summary: Summary, fold: &Fold<'_, Account>) -> Summary {
#         if let AccountEvent::AccountOpened { customer_id, .. } = fold.event {
#             summary.customer_id = Some(customer_id.clone());
#         }
#         summary
#     }
# }
impl ValidatesView<AccountSummary> for AccountSummary {
    fn validate(&self, read: &ReadRequest<'_, CurrentActor>, summary: Option<&Summary>) -> Result<(), NotOwner> {
        must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
    }
}
# let bank = Model::builder("Bank")
#     .aggregate(Account)
#     .view(AccountSummary.validated_by(|_| AccountSummary))
#     .build()
#     .unwrap();
# let opened = AccountEvent::AccountOpened { customer_id: Str::new("c-1"), owner: Str::new("sam"), tax_id: Redacted::new(Str::new("tax-sam")) };
# Story::new()
#     .given(&Account::at("a-1"), [opened])
#     .provide(CurrentActor::Customer(Str::new("c-1")))
#     .read(AccountSummary, "a-1", Summary { customer_id: Some(Str::new("c-1")), ..Summary::default() })
#     .provide(CurrentActor::Customer(Str::new("c-2")))
#     .read_rejected(AccountSummary, "a-1")
#     .rejected(NotOwner)
#     .check_on(&InMemory::new(bank));
```

A client's read is judged, in a `Domain.validate` span: `Host::view_as(V, key, &caller)` and a story's
`read(V, key, expected)`, `read_none(V, key)` (no event reached the key) and `read_rejected(V, key)`; a read sent
without the context the view declares dies, naming it. <!-- test: tests/bank/reads.rs::a_read_without_its_context_fails_naming_it --> A read from inside the model is not (`Host::view`,
`Effects::view`, a rule's `World`, a story's `view` and `emitted` steps), as upstream judges only a read through an
Api. A stream says who reads it the same way, `#[stream(.., context = CurrentActor, rejection = NotOwner)]`, with
`.stream(St.validated_by(make))` and `read::ValidatesStream<St>`, judged on the key's latest entry.


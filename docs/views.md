Up: [README.md](../README.md)

## Views

A view folds events into state per key. <!-- test: tests/bank/views.rs::a_view_folds_every_source_its_type_lists_into_one_key_space --> It lists its sources on its type, as a policy does: aggregates, or other
views' emitted events (`Emitted<V>`), so views can be built over views (a cycle is a `DefinitionError`). <!-- test: tests/bank/views.rs::views_must_fold_views_of_the_model_and_no_cycle --> It
implements `Folds<S>` for each source it lists, and is registered once, `.view(LargeMovements)`. <!-- test: tests/bank/views.rs::a_view_lists_each_source_once_and_is_registered_once -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::view::Emitted;
# use std::convert::Infallible;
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
// Left out: `state = ()` (it keeps none), `event = Infallible` (it emits none), and who reads it (see "Who reads a view").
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
  which. <!-- test: tests/bank/views.rs::a_view_keys_events_by_its_sources_state --> <!-- test: tests/bank/views.rs::routes_share_one_key_space --> Every route shares the view's one key space. <!-- test: tests/bank/views.rs::routes_share_one_key_space -->
- `Fold` carries the key, route, source, event, the source's state after it (a view's, or `()` for an
  aggregate), the event's `envelope`: its sequence number and time, and the `command_id` and
  `correlation_id` of the command that recorded it, and its `position` among the events the key folded, from 1
  (routes to the key share it; a rewrite, which folds the view again, numbers them again). A projection's handler
  gets its inputs as a `Fold` too. <!-- test: tests/history/rewrites/revisions.rs::a_view_key_numbers_its_folds_and_a_rewrite_numbers_them_again --> <!-- test: tests/runs/envelopes.rs::a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event --> <!-- test: tests/runs/envelopes.rs::a_fold_carries_its_key_source_sequence_number_and_commit_time --> <!-- test: tests/bank/reads.rs::the_requester_reads_a_transfers_status_and_the_recipient_their_own_accounts_transfers --> <!-- test: tests/bank/views.rs::a_stateless_view_folds_another_views_events_and_state --> A view with `State = ()` keeps no state of its own.
- `emit` returns the events the view emits for one fold, given the key's state before and after. <!-- test: tests/bank/fraud.rs::split_withdrawals_that_cross_the_daily_threshold_are_reviewed --> <!-- test: tests/bank/views.rs::a_view_emits_events_with_its_state --> Each is
  delivered, with the view's state, to the views and policies over `Emitted<V>` (`Trigger::state`), and recorded
  per key for the `emitted` steps (`World::emitted`). <!-- test: tests/stories/story/steps.rs::a_view_consumes_another_views_events_with_its_state --> <!-- test: tests/bank/views.rs::a_policy_reacts_to_a_views_events_with_its_state --> <!-- test: tests/bank/views.rs::a_view_emits_events_with_its_state --> <!-- test: tests/bank/views.rs::a_rule_reads_what_a_view_emitted_per_key --> A view emits only its `Event` type: the type is its
  declaration. A model defined at run time declares its tags with `ViewSpec::events`, and an event it does not
  declare fails the story. <!-- test: src/dynamic/binding/tests/declarations.rs::an_undeclared_event_fails_what_recorded_it_and_commits_nothing -->
- History (`given`) reaches views, and what they emit reaches other views, never policies. <!-- test: tests/stories/story/steps.rs::history_reaches_views_but_never_policies --> <!-- test: tests/stories/story/steps.rs::a_view_consumes_another_views_events_with_its_state -->

### Who reads a view

A view that says who reads it declares the request context a client's read is sent with and what refuses one
(`#[view(.., context = CurrentActor, rejection = NotOwner)]`), and the model takes it with its validator
(upstream's `View.toLayer(validate)`). A view that judges its own reads (`impl Validates<AccountSummary> for
AccountSummary`, below) is registered as it is, `.view(AccountSummary)`; a validator that needs the run's resources
comes with it, `.view(V.validated_by(make))`, built afresh each run, where the view that is its own validator is the
one value every run shares. <!-- test: tests/platform/host/reads.rs::a_validator_reads_what_its_run_resolved -->
A view that declares neither, derived or by hand, is one anyone reads, registered as it is (the derive refuses the
default written out, `context = ()` or `rejection = Infallible`: a guard it does not have is left out). <!-- test: src/view/fold.rs - view::fold::View (compile fail) --> <!-- test: src/view/fold.rs - view::fold::View --> <!-- test: src/stream.rs - stream::Stream --> A guarded view with no validator does not compile, and the error says
what to add (a model defined at run time is refused with `UnvalidatedRead`). <!-- test: src/model/builder.rs - model::builder::ModelBuilder::view (compile fail) --> <!-- test: src/dynamic/binding/tests/checks.rs::a_view_or_a_stream_that_guards_its_reads_needs_its_validator --> The validator implements `read::Validates<V>`: it judges each read
from who reads (`read.context()`), how (`read.mode()`), the key and the key's state, or `None` before any event
reached it: <!-- test: tests/bank/reads.rs::a_view_is_a_security_boundary_owners_and_agents_read_it_others_are_rejected --> <!-- test: tests/bank/reads.rs::only_an_agent_reads_an_accounts_activity --> <!-- test: tests/bank/reads.rs::a_read_after_support_reassigns_the_account_refuses_its_old_owner --> <!-- test: tests/bank/reads.rs::a_key_no_event_reached_is_read_as_nothing -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::read::{ReadRequest, Validates};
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
impl Validates<AccountSummary> for AccountSummary {
    fn validate(&self, read: &ReadRequest<'_, CurrentActor>, summary: Option<&Summary>) -> Result<(), NotOwner> {
        must_own(read.context(), summary.and_then(|summary| summary.customer_id.as_ref()))
    }
}
# let bank = Model::builder("Bank")
#     .aggregate(Account)
#     .view(AccountSummary)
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
`read(V, key, expected)`, `read_none(V, key)` (no event reached the key) and `read_rejected(V, key)`; a story's read
without the context the view declares does not compile (`AccountSummary` needs `.provide(CurrentActor)` before it), <!-- test: src/story/typed/environment.rs - story::typed::environment::Story<R,L,X>::provide (compile fail) --> and
a host's dies, naming it. <!-- test: tests/platform/host/reads.rs::a_view_is_read_as_its_validator_judges_the_caller --> <!-- test: tests/platform/telemetry/reads.rs::a_validator_judges_each_read_in_a_span_that_continues_the_read --> A read from inside the model is not (`Host::view`,
`Effects::view`, a rule's `World`, a story's `view` and `emitted` steps), as upstream judges only a read through an
Api. <!-- test: tests/bank/transfers.rs::a_transfer_from_someone_elses_account_fails_without_moving_money --> <!-- test: tests/bank/transfers.rs::a_transfer_completes_the_process_manager_drives_both_accounts --> <!-- test: tests/platform/host/reads.rs::a_read_from_inside_the_model_is_not_judged --> A stream says who reads it the same way, `#[stream(.., context = CurrentActor, rejection = NotOwner)]`, with
`read::Validates<Entry<St>>`, judged on the key's latest entry: `.stream(AccountCard)` for one that judges its own
reads, `.stream(St.validated_by(make))` for another validator, and `.stream(St)` for one anyone reads. <!-- test: tests/platform/host/reads.rs::a_stream_registered_with_another_validator_is_judged_by_it --> <!-- test: src/model/builder.rs - model::builder::ModelBuilder::stream (compile fail) --> <!-- test: tests/platform/host/reads.rs::a_stream_is_peeked_at_and_listed_as_its_validator_judges_the_caller --> <!-- test: tests/bank/reads.rs::a_streams_reader_is_judged_on_the_keys_latest_entry -->


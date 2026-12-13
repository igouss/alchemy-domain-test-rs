Up: [README.md](../README.md)

## Decisions

A decision decides one command against several aggregate instances at once: it reads every instance the
command names, decides against all their states together, and records events on them. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/decisions/deciding.rs::history_on_one_instance_decides_a_command_about_another --> Every event commits,
or none does. <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance --> It keeps no state of its own: each instance folds what is recorded on it with its own `evolve`,
so views, projections, policies and each aggregate's rules see those events like any other. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/decisions/deciding.rs::a_projection_follows_what_a_decision_records --> <!-- test: tests/bank/customers.rs::registering_claims_the_username_with_it_then_opens_a_main_account --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance --> The model of
`tests/verification/decisions/`, whose accounts move money with a decision (the example bank moves it with a saga):

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::decision::{Decision, Slot};
#
# #[derive(Clone, Debug, PartialEq, Message)]
# pub enum AccountEvent {
#     Deposited { amount: i64 },
#     TransferSent { to: String, amount: i64 },
#     TransferReceived { from: String, amount: i64 },
# }
#
# #[derive(Clone, Debug, Default, PartialEq, Message)]
# pub struct Balance { pub balance: i64 }
#
# #[derive(Debug, Block)]
# pub struct Account;
#
# impl Aggregate for Account {
#     type State = Balance;
#     type Event = AccountEvent;
#     type Commands = ();
#     fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
#         let balance = match event {
#             AccountEvent::Deposited { amount } | AccountEvent::TransferReceived { amount, .. } => {
#                 account.balance + amount
#             }
#             AccountEvent::TransferSent { amount, .. } => account.balance - amount,
#         };
#         Balance { balance }
#     }
# }
#
# #[derive(Clone, Debug, PartialEq, Message)]
# pub struct InsufficientFunds { pub balance: i64 }
#
# fn main() -> Result<(), Box<dyn std::error::Error>> {
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = InsufficientFunds, reply = Balance)]
pub struct TransferMoney { pub from: String, pub to: String, pub amount: i64 }

#[derive(Debug)]
pub struct Transfer;

impl Decision for Transfer {
    type Command = TransferMoney;                  // it is named after its command, `TransferMoney`, as upstream's is
    type Reads = (Slot<Account>, Slot<Account>);   // a Vec<Slot<A>> for several, a tuple of up to 6
    fn reads(cmd: &TransferMoney) -> (String, String) {
        (cmd.from.clone(), cmd.to.clone())         // an id per slot
    }
    fn decide((from, to): &mut Self::Reads, cmd: &TransferMoney, _: &Cx<'_>) -> Result<(), InsufficientFunds> {
        let balance = from.state().balance;
        if cmd.amount > balance {
            return Err(InsufficientFunds { balance });
        }
        from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
        to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
        Ok(())
    }
    fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
        from.state().clone()
    }
}

let bank = Model::builder("Bank").aggregate(Account).decision(Transfer).build()?;
# let (a, b) = (Account::at("a"), Account::at("b"));
# let transfer = |amount| TransferMoney { from: "a".into(), to: "b".into(), amount };
# Story::new()
#     .given(&a, [AccountEvent::Deposited { amount: 10 }])
#     .when(transfer(4))
#     .then(&a, [AccountEvent::TransferSent { to: "b".into(), amount: 4 }])
#     .then(&b, [AccountEvent::TransferReceived { from: "a".into(), amount: 4 }])
#     .replied(Balance { balance: 6 })
#     .when(transfer(7))
#     .rejected(InsufficientFunds { balance: 6 })
#     .check_on(&InMemory::new(bank));
# Ok(())
# }
```

- `when`, `fx.send` and `Verify`'s `act` take a decision's command like any other; `then` asserts each
  instance's events. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/decisions/instances.rs::a_receipt_names_every_instance_read_in_the_order_they_commit --> <!-- test: tests/verification/decisions/verifying.rs::verify_runs_a_decisions_command_like_any_other --> A rejection records nothing; recording nothing accepts the command. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/decisions/deciding.rs::a_decision_that_records_nothing_accepts_its_command -->
- A decision records only on what it read: an instance it did not read has no `Slot`. Two slots of one
  instance are one instance: what either records commits on it, in the order recorded. <!-- test: tests/verification/decisions/instances.rs::two_slots_of_one_instance_are_one_instance -->
- The instances commit in the order of their streams' names (`Account/a` before `Account/b`), as upstream's
  Kernel commits them. <!-- test: tests/verification/decisions/instances.rs::a_receipt_names_every_instance_read_in_the_order_they_commit --> A slot's `state` and `version` are as the decision read them; in `reply`, as they are
  after the events. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/decisions/instances.rs::a_slot_is_read_at_its_version_and_replies_at_the_version_after -->
- `fx.send_as(id, command)` sends under an id of the policy's or saga's own (upstream's `send(command, {
  commandId })`): sent again under it, the command is answered its first receipt; another command under it
  is not applied, `Refused::CommandIdReused`. <!-- test: tests/runs/command_ids.rs::a_policy_sends_under_an_id_of_its_own_once_and_learns_when_another_command_took_it --> `fx.send` sends under an id derived for it. <!-- test: tests/runs/envelopes.rs::a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event -->
- `fx.send` returns a `Receipt { reply, commits, events }`: each stream the command was decided on, with its
  version after it, and the events it committed. <!-- test: tests/verification/decisions/instances.rs::a_receipt_names_every_instance_read_in_the_order_they_commit --> <!-- test: tests/verification/decisions/instances.rs::a_receipt_carries_the_reply_and_the_events_the_command_committed --> An aggregate's command has one; a decision's has every instance it read, in the order they commit,
  whether it recorded there or not. <!-- test: tests/verification/decisions/instances.rs::a_receipt_names_every_instance_read_in_the_order_they_commit --> A service `provide_with` makes sees every instance the command names
  (`Sent::targets`), in the order the decision names them. <!-- test: tests/verification/decisions/instances.rs::a_service_made_for_a_decisions_command_sees_every_instance_it_names -->
- A decision reading an aggregate the model lacks is a problem of the model (`build` refuses it). <!-- test: tests/verification/decisions/definition.rs::a_model_without_the_decision_cannot_decide_its_command --> A model
  without the decision fails the `when` that sends its command. <!-- test: tests/verification/decisions/definition.rs::a_model_without_the_decision_cannot_decide_its_command -->
- `transitions()` (upstream's decision `transitions`) are rules about each step it takes, about the instances
  together, which no one aggregate's rule can say. <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> A `DecisionStep` reads as an aggregate's `Step` does: each
  instance as the decision read it (`before()`) and as it is after its events (`after()`), the command, the
  events (`events()`, or `events_of(A)`), and the request context the command was sent with (`get::<T>()`): <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> <!-- test: tests/verification/decisions/verifying.rs::a_decisions_rule_reads_the_command_its_events_and_its_context -->

  ```rust
  # use alchemy_domain_test::prelude::*;
  # use alchemy_domain_test::decision::{Decision, DecisionTransition, Slot};
  #
  # #[derive(Clone, Debug, PartialEq, Message)]
  # pub enum AccountEvent {
  #     Deposited { amount: i64 },
  #     TransferSent { to: String, amount: i64 },
  #     TransferReceived { from: String, amount: i64 },
  # }
  #
  # #[derive(Clone, Debug, Default, PartialEq, Message)]
  # pub struct Balance { pub balance: i64 }
  #
  # #[derive(Debug, Block)]
  # pub struct Account;
  #
  # impl Aggregate for Account {
  #     type State = Balance;
  #     type Event = AccountEvent;
  #     type Commands = ();
  #     fn evolve(account: Balance, event: &AccountEvent, _: &Envelope<'_>) -> Balance {
  #         let balance = match event {
  #             AccountEvent::Deposited { amount } | AccountEvent::TransferReceived { amount, .. } => {
  #                 account.balance + amount
  #             }
  #             AccountEvent::TransferSent { amount, .. } => account.balance - amount,
  #         };
  #         Balance { balance }
  #     }
  # }
  #
  # #[derive(Clone, Debug, PartialEq, Message)]
  # pub struct InsufficientFunds { pub balance: i64 }
  #
  # #[derive(Clone, Debug, PartialEq, Message, Command)]
  # #[command(rejection = InsufficientFunds, reply = Balance)]
  # pub struct TransferMoney { pub from: String, pub to: String, pub amount: i64 }
  #
  # #[derive(Debug)]
  # pub struct Transfer;
  #
  # impl Decision for Transfer {
  #     type Command = TransferMoney;
  #     type Reads = (Slot<Account>, Slot<Account>);
  #     fn reads(cmd: &TransferMoney) -> (String, String) {
  #         (cmd.from.clone(), cmd.to.clone())
  #     }
  #     fn decide((from, to): &mut Self::Reads, cmd: &TransferMoney, _: &Cx<'_>) -> Result<(), InsufficientFunds> {
  #         from.record(AccountEvent::TransferSent { to: cmd.to.clone(), amount: cmd.amount });
  #         to.record(AccountEvent::TransferReceived { from: cmd.from.clone(), amount: cmd.amount });
  #         Ok(())
  #     }
  #     fn reply((from, _): &Self::Reads, _: &TransferMoney) -> Balance {
  #         from.state().clone()
  #     }
  fn transitions() -> Vec<DecisionTransition<Self>> {
      vec![DecisionTransition::new(
          "MoneyIsConserved",
          rule!(|step| {
              let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
              total(step.after()) == total(step.before())
          }),
      )]
  }
  # }
  #
  # let bank = Model::builder("Bank").aggregate(Account).decision(Transfer).build().unwrap();
  # Verify::new(&InMemory::new(bank))
  #     .commands([act(TransferMoney { from: "a".into(), to: "b".into(), amount: 4 })])
  #     .check();
  ```

  As upstream's (Decision.ts: "Nothing runs one when a command arrives"), a story never holds a command to
  them. <!-- test: tests/verification/decisions/verifying.rs::a_story_holds_no_step_to_a_decisions_rule --> `Verify` holds every step that records an event to them, as upstream's search does (ModelSearch.ts),
  and reports one broken as `TransferMoney.MoneyIsConserved (transition) is broken`, with the sequence. <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> They
  are checked, never proved: upstream's `Prove.decision` is not ported (`Unproved::Decision`). <!-- test: tests/verification/decisions/verifying.rs::verify_runs_a_decisions_command_like_any_other --> A lock
  keeps them as they are written, as upstream's does: one whose text changed, but for what a formatter changes,
  fails against it (`TransferMoney.MoneyIsConserved changed from the rule locked in transfers.lock: only an
  invariant or a transition of an aggregate is compared with the one it was`). <!-- test: tests/verification/decisions/verifying.rs::a_decisions_rule_is_locked_as_it_is_written --> The dynamic
  layer's `DecisionSpec::transition` takes a closure over a `StepVal<'_, [SlotVal]>`, written in `rule!`. An aggregate's transitions are held
  to the events a decision records on its instance too, with the decision's command. <!-- test: tests/verification/decisions/verifying.rs::an_aggregates_rule_is_held_to_what_a_decision_records_with_its_command -->
- `Reads` is sealed: a `Slot<A>`, a `Vec<Slot<A>>` or a tuple of up to six of those (nested for more). The
  aggregates a decision reads come from that type, so what the model checks it hosts cannot differ from what the
  decision reads. <!-- test: tests/verification/decisions/definition.rs::a_model_without_the_decision_cannot_decide_its_command --> A slot is named where `decide` takes the tuple apart (upstream names it in `reads: {from, to}`).


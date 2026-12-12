Up: [README.md](../README.md)

## Decisions

A decision decides one command against several aggregate instances at once: it reads every instance the
command names, decides against all their states together, and records events on them. Every event commits,
or none does. It keeps no state of its own: each instance folds what is recorded on it with its own `evolve`,
so views, projections, policies and each aggregate's rules see those events like any other. The model of
`tests/verification/decisions/`, whose accounts move money with a decision (the example bank moves it with a saga):

```rust
#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = InsufficientFunds, reply = Balance)]
pub struct TransferMoney { pub from: String, pub to: String, pub amount: i64 }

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

Model::builder("Bank").aggregate(Account).decision(Transfer)
```

- `when`, `fx.send` and `Verify`'s `act` take a decision's command like any other; `then` asserts each
  instance's events. A rejection records nothing; recording nothing accepts the command.
- A decision records only on what it read: an instance it did not read has no `Slot`. Two slots of one
  instance are one instance: what either records commits on it, in the order recorded.
- The instances commit in the order of their streams' names (`Account/a` before `Account/b`), as upstream's
  Kernel commits them. A slot's `state` and `version` are as the decision read them; in `reply`, as they are
  after the events.
- `fx.send_as(id, command)` sends under an id of the policy's or saga's own (upstream's `send(command, {
  commandId })`): sent again under it, the command is answered its first receipt; another command under it
  is not applied, `Refused::CommandIdReused`. `fx.send` sends under an id derived for it.
- `fx.send` returns a `Receipt { reply, commits, events }`: each stream the command was decided on, with its
  version after it, and the events it committed. An aggregate's command has one; a decision's has every instance it read, in the order they commit,
  whether it recorded there or not. A service `provide_with` makes sees every instance the command names
  (`Sent::targets`), in the order the decision names them.
- A decision reading an aggregate the model lacks is a problem of the model (`build` refuses it). A model
  without the decision fails the `when` that sends its command.
- `transitions()` (upstream's decision `transitions`) are rules about each step it takes, about the instances
  together, which no one aggregate's rule can say. A `DecisionStep` reads as an aggregate's `Step` does: each
  instance as the decision read it (`before()`) and as it is after its events (`after()`), the command, the
  events (`events()`, or `events_of(A)`), and the request context the command was sent with (`get::<T>()`):

  ```rust
  fn transitions() -> Vec<DecisionTransition<Self>> {
      vec![DecisionTransition::new("MoneyIsConserved", |step| {
          let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
          total(step.after()) == total(step.before())
      })]
  }
  ```

  As upstream's (Decision.ts: "Nothing runs one when a command arrives"), a story never holds a command to
  them. `Verify` holds every step that records an event to them, as upstream's search does (ModelSearch.ts),
  and reports one broken as `TransferMoney.MoneyIsConserved (transition) is broken`, with the sequence. They
  are checked, never proved: upstream's `Prove.decision` is not ported (`Unproved::Decision`). The dynamic
  layer's `DecisionSpec::transition` takes a `StepVal<'_, [SlotVal]>`. An aggregate's transitions are held
  to the events a decision records on its instance too, with the decision's command.
- `Reads` is sealed: a `Slot<A>`, a `Vec<Slot<A>>` or a tuple of up to six of those (nested for more). The
  aggregates a decision reads come from that type, so what the model checks it hosts cannot differ from what the
  decision reads. A slot is named where `decide` takes the tuple apart (upstream names it in `reads: {from, to}`).


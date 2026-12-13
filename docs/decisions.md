Up: [README.md](../README.md)

## Decisions

A decision decides one command against several aggregate instances at once: it reads every instance the command
names, decides against their states together, and records events on them; every event commits, or none does.
It keeps no state of its own: each instance folds what is recorded on it with its own `evolve`, so views,
projections, policies and each aggregate's rules see those events like any other. Use one where a rule spans
instances (money moved between two accounts) and a saga's steps would let another command in between. <!-- test: tests/verification/decisions/deciding.rs::a_decisions_command_records_on_each_instance_replies_and_rejects --> <!-- test: tests/verification/enforced_invariants/hosts.rs::a_decision_that_would_break_one_commits_on_no_instance -->

```rust
# use alchemy_domain_test::prelude::*;
# use alchemy_domain_test::decision::{Decision, DecisionReplies, DecisionTransition, Slot};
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
    type Command = TransferMoney;                  // it is named after its command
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
    fn transitions() -> Vec<DecisionTransition<Self>> {   // rules over the instances together
        vec![DecisionTransition::new(
            "MoneyIsConserved",
            rule!(|step| {
                let total = |(from, to): &Self::Reads| from.state().balance + to.state().balance;
                total(step.after()) == total(step.before())
            }),
        )]
    }
}

impl DecisionReplies for Transfer {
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

A decision whose command declares a reply gives it in `DecisionReplies`, from each instance as it is after the
events; one whose command has none writes nothing. The aggregates a decision reads come from its `Reads` type, so the model checks it holds each of them, and a
decision can record only on an instance it read.
Its `transitions()` are rules about each step it takes over the instances together, which no one aggregate's
rule can say. A story never holds a command to them; `Verify`
holds every step that records an event to them. They are checked, never proved:
upstream's `Prove.decision` is not ported (see [What is not ported](what-is-not-ported.md)). <!-- test: tests/verification/decisions/verifying.rs::a_step_that_breaks_a_decisions_rule_is_found_with_its_story --> <!-- test: tests/verification/decisions/verifying.rs::a_story_holds_no_step_to_a_decisions_rule -->

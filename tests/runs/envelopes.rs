//! What a policy and a view are told of an event's envelope (upstream's `envelope`): the command
//! that recorded it and its flow; history is a flow of its own.

use alchemy_domain_test::aggregate::Ref;
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::rewrite::{Compaction, Compacts};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::{Emitted, To};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Fold, Folds, Handles, InMemory,
    Message, Model, Policy, Reacts, Story, Trigger, View, story,
};
use std::cell::RefCell;
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum AccountEvent {
    Deposited { note: String },
}

#[derive(Debug, Block)]
pub(crate) struct Account;

impl Aggregate for Account {
    type State = ();
    type Event = AccountEvent;
    type Commands = Deposit;
    fn evolve((): (), _: &AccountEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Deposit {
    pub id: String,
    pub note: String,
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Infallible> {
        Ok(vec![AccountEvent::Deposited { note: cmd.note.clone() }])
    }
    fn reply((): &(), _: &Deposit) {}
}

/// Mirrors each deposit to a-1 on `mirror`, noting the trigger's command
/// and flow.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
pub(crate) struct Mirror;

impl Reacts<Account> for Mirror {
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        if trigger.source.id() != "a-1" {
            return;
        }
        let _ = cx
            .send(Deposit {
                id: "mirror".into(),
                note: format!("{} in {}", trigger.command_id, trigger.correlation_id),
            })
            .await;
    }
}

/// The last command each account's key folded, and its flow.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct LastFolded {
    pub command_id: String,
    pub correlation_id: String,
}

#[derive(Debug, View)]
#[view(state = LastFolded, sources(Account))]
pub(crate) struct Folded;

impl Folds<Account> for Folded {
    fn fold(_: LastFolded, fold: &Fold<'_, Account>) -> LastFolded {
        LastFolded {
            command_id: fold.envelope.command_id.into(),
            correlation_id: fold.envelope.correlation_id.into(),
        }
    }
}

fn in_memory() -> InMemory {
    InMemory::new(
        Model::builder("Mirrored")
            .aggregate(Account)
            .policy(|_| Mirror)
            .view(Folded)
            .build()
            .unwrap(),
    )
}

#[test]
#[story]
fn a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event() {
    Story::new()
        .when(Deposit { id: "a-1", note: "first" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "first" }])
        .then(&Account::at("mirror"), [AccountEvent::Deposited { note: "story:1 in story:1" }])
        .view(Folded, "a-1", LastFolded { command_id: "story:1", correlation_id: "story:1" })
        // What the policy sent has an id of its own, in the flow it reacted to.
        .view(
            Folded,
            "mirror",
            LastFolded {
                command_id: "policy Mirror ← Deposited (Account/a-1#1):1",
                correlation_id: "story:1",
            },
        )
        .check_on(&in_memory());
}

#[test]
#[story]
fn history_is_a_flow_of_its_own() {
    Story::new()
        .given(&Account::at("a-2"), [AccountEvent::Deposited { note: "before" }])
        .view(Folded, "a-2", LastFolded { command_id: "given", correlation_id: "given" })
        .check_on(&in_memory());
}

/// Every deposit, as one key folded it: the key, the account it came from,
/// its number on the account's stream and the day it was committed.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) struct Stamps {
    pub seen: Vec<String>,
}

#[derive(Debug, View)]
#[view(state = Stamps, sources(Account))]
pub(crate) struct Stamped;

impl Folds<Account> for Stamped {
    fn keys(_: &Ref<Account>, _: &AccountEvent, (): &()) -> Vec<To> {
        vec![To::key("all")]
    }
    fn fold(mut stamps: Stamps, fold: &Fold<'_, Account>) -> Stamps {
        let day = &fold.envelope.at().to_iso()[..10];
        stamps.seen.push(format!(
            "{} ← {}#{} on {day}",
            fold.key,
            fold.source.id(),
            fold.envelope.seq
        ));
        stamps
    }
}

#[test]
#[story]
fn a_fold_carries_its_key_source_sequence_number_and_commit_time() {
    let model = Model::builder("Stamped").aggregate(Account).view(Stamped).build().unwrap();
    Story::new()
        .clock("2026-01-01T23:00:00Z")
        .when(Deposit { id: "a-1", note: "first" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "first" }])
        .advance(Duration::from_hours(2))
        .when(Deposit { id: "a-1", note: "second" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "second" }])
        .view(
            Stamped,
            "all",
            Stamps { seen: vec!["all ← a-1#1 on 2026-01-01", "all ← a-1#2 on 2026-01-02"] },
        )
        .check_on(&InMemory::new(model));
}

/// Notes on `stamps` each deposit to a-1, with its number on the account's
/// stream and the day it was committed.
#[derive(Debug, Policy)]
#[policy(sources(Account))]
pub(crate) struct Stamp;

impl Reacts<Account> for Stamp {
    async fn react(&self, cx: Effects, trigger: Trigger<Account>) {
        if trigger.source.id() != "a-1" {
            return;
        }
        let day = &trigger.at.to_iso()[..10];
        let _ = cx
            .send(Deposit { id: "stamps".into(), note: format!("#{} on {day}", trigger.seq) })
            .await;
    }
}

#[test]
#[story]
fn a_trigger_carries_its_events_sequence_number_and_commit_time() {
    let model = Model::builder("Stamping").aggregate(Account).policy(|_| Stamp).build().unwrap();
    Story::new()
        .clock("2026-01-01T23:00:00Z")
        .when(Deposit { id: "a-1", note: "first" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "first" }])
        .advance(Duration::from_hours(2))
        .when(Deposit { id: "a-1", note: "second" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "second" }])
        .then(
            &Account::at("stamps"),
            [
                AccountEvent::Deposited { note: "#1 on 2026-01-01" },
                AccountEvent::Deposited { note: "#2 on 2026-01-02" },
            ],
        )
        .check_on(&InMemory::new(model));
}

/// Passes each deposit on, emitted.
#[derive(Debug, View)]
#[view(event = AccountEvent, sources(Account))]
pub(crate) struct Echo;

impl Folds<Account> for Echo {
    fn fold((): (), _: &Fold<'_, Account>) {}
    fn emit(fold: &Fold<'_, Account>, (): &(), (): &()) -> Vec<AccountEvent> {
        vec![fold.event.clone()]
    }
}

/// Notes on `echoed` the command and flow of what the echo emits for the mirror.
#[derive(Debug, Policy)]
#[policy(sources(Emitted<Echo>))]
pub(crate) struct NoteEcho;

impl Reacts<Emitted<Echo>> for NoteEcho {
    async fn react(&self, cx: Effects, trigger: Trigger<Emitted<Echo>>) {
        if trigger.key != "mirror" {
            return;
        }
        let note = format!("{} in {}", trigger.command_id, trigger.correlation_id);
        let _ = cx.send(Deposit { id: "echoed".into(), note }).await;
    }
}

#[test]
#[story]
fn a_trigger_a_view_emitted_carries_the_command_and_the_flow_its_key_folded() {
    let model = Model::builder("Echoed")
        .aggregate(Account)
        .policy(|_| Mirror)
        .view(Echo)
        .policy(|_| NoteEcho)
        .build()
        .unwrap();
    Story::new()
        .when(Deposit { id: "a-1", note: "first" })
        .then(&Account::at("a-1"), [AccountEvent::Deposited { note: "first" }])
        .then(&Account::at("mirror"), [AccountEvent::Deposited { note: "story:1 in story:1" }])
        .then(
            &Account::at("echoed"),
            [AccountEvent::Deposited {
                note: "policy Mirror ← Deposited (Account/a-1#1):1 in story:1",
            }],
        )
        .check_on(&InMemory::new(model));
}

/// Rolls an account up into one deposit.
#[derive(Debug, Block)]
pub(crate) struct RollUp;

impl Compaction for RollUp {
    type Aggregate = Account;
    fn rollup((): &(), _: &str, _: u64) -> Vec<AccountEvent> {
        vec![AccountEvent::Deposited { note: "rolled up".into() }]
    }
}

impl Compacts<RollUp> for RollUp {}

/// The command and the flow of each event a projection was given.
#[derive(Default)]
pub(crate) struct Given(RefCell<Vec<(String, String)>>);

/// Keeps the command and the flow of every account event.
#[derive(Projection)]
#[projection(sources(Account))]
pub(crate) struct Flows {
    given: Rc<Given>,
}

impl Projects<Account> for Flows {
    fn project(&self, input: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        let envelope = &input.envelope;
        let flow = (envelope.command_id.to_string(), envelope.correlation_id.to_string());
        self.given.0.borrow_mut().push(flow);
        Ok(())
    }
}

#[test]
#[story]
fn a_compactions_roll_up_is_a_flow_named_after_its_command_id() {
    let model = Model::builder("Rolled")
        .aggregate(Account)
        .projection(|resources| Flows { given: resources.shared() })
        .compaction(RollUp, |_| RollUp)
        .build()
        .unwrap();
    let a2 = Account::at("a-2");
    Story::new()
        .given(&a2, [AccountEvent::Deposited { note: "before" }])
        .compact(&a2, RollUp)
        .then(&a2, [AccountEvent::Deposited { note: "rolled up" }])
        .resource::<Given>(|given| {
            *given.0.borrow()
                == [
                    ("given".into(), "given".into()),
                    ("compact:RollUp:1".into(), "compact:RollUp:1".into()),
                ]
        })
        .check_on(&InMemory::new(model));
}

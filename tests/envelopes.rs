//! What a policy and a view are told of an event's envelope: the command
//! that recorded it and the flow it belongs to (upstream's `envelope` on a
//! trigger and on a view's context).

use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum AccountEvent {
    Deposited { note: String },
}

#[derive(Debug)]
pub struct Account;

impl Aggregate for Account {
    const NAME: &'static str = "Account";
    type State = ();
    type Event = AccountEvent;
    type Commands = Deposit;
    fn evolve((): (), _: &AccountEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Deposit {
    pub id: String,
    pub note: String,
}

impl Command for Deposit {
    const NAME: &'static str = "Deposit";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Deposit> for Account {
    fn target(command: &Deposit) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Deposit, _: &Cx<'_>) -> Result<Vec<AccountEvent>, Never> {
        Ok(vec![AccountEvent::Deposited {
            note: cmd.note.clone(),
        }])
    }
    fn reply((): &(), _: &Deposit) {}
}

/// Mirrors each deposit to a-1 on `mirror`, noting the trigger's command
/// and flow.
#[derive(Debug, Default)]
pub struct Mirror;

impl Policy for Mirror {
    const NAME: &'static str = "Mirror";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Account>();
    }
}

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
pub struct LastFolded {
    pub command_id: String,
    pub correlation_id: String,
}

#[derive(Debug)]
pub struct Folded;

impl View for Folded {
    const NAME: &'static str = "Folded";
    type State = LastFolded;
    type Event = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Account>();
    }
}

impl Folds<Account> for Folded {
    fn fold(_: LastFolded, fold: &Fold<'_, Account>) -> LastFolded {
        LastFolded {
            command_id: fold.envelope.command_id.into(),
            correlation_id: fold.envelope.correlation_id.into(),
        }
    }
}

fn story() -> Story {
    Story::new(
        Model::builder("Mirrored")
            .aggregate::<Account>()
            .policy::<Mirror>()
            .view::<Folded>()
            .build()
            .unwrap(),
    )
}

fn deposited(note: &str) -> AccountEvent {
    AccountEvent::Deposited { note: note.into() }
}

#[test]
fn a_trigger_and_a_fold_carry_the_command_and_the_flow_of_their_event() {
    let mirrored = "policy Mirror ← Deposited (Account/a-1#1):1";
    story()
        .scenario()
        .when(Deposit {
            id: "a-1".into(),
            note: "first".into(),
        })
        .then(&Account::at("a-1"), [deposited("first")])
        .then(&Account::at("mirror"), [deposited("story:1 in story:1")])
        .view::<Folded>(
            "a-1",
            LastFolded {
                command_id: "story:1".into(),
                correlation_id: "story:1".into(),
            },
        )
        // What the policy sent has an id of its own, in the flow it reacted to.
        .view::<Folded>(
            "mirror",
            LastFolded {
                command_id: mirrored.into(),
                correlation_id: "story:1".into(),
            },
        )
        .check();
}

#[test]
fn history_is_a_flow_of_its_own() {
    story()
        .scenario()
        .given(&Account::at("a-2"), [deposited("before")])
        .view::<Folded>(
            "a-2",
            LastFolded {
                command_id: "given".into(),
                correlation_id: "given".into(),
            },
        )
        .check();
}

//! What a model defined at run time is told of an event's envelope: a
//! trigger, a delivery a view keys, and a fold each carry the command that
//! recorded the event and the flow it belongs to.

use super::*;
use alchemy_domain_test::dynamic::{Check, DeliveryVal, FoldVal, TriggerVal};
use alchemy_domain_test::view::To;

/// A note of a model defined at run time: on an account, some text.
#[derive(Clone, Debug, PartialEq)]
struct Note {
    tag: &'static str,
    account: String,
    text: String,
}

impl Message for Note {
    fn tag(&self) -> &str {
        self.tag
    }
    fn seal(&mut self, _: &mut alchemy_domain_test::vault::Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

fn note(tag: &'static str, account: &str, text: &str) -> Val {
    Val::new(Note {
        tag,
        account: account.into(),
        text: text.into(),
    })
}

fn of_note(value: &Val) -> Result<&Note, Fault> {
    value
        .downcast_ref::<Note>()
        .ok_or_else(|| Fault::new("not a Note"))
}

fn account() -> Origin {
    Origin::Aggregate(Name::from("Account"))
}

/// Accounts that note what they are told; `Mirror` notes each note on a-1
/// on the account its trigger's flow names, with the trigger's command;
/// `Flows` keys each note by its flow and keeps the command it folded last.
fn mirrored() -> alchemy_domain_test::model::Model {
    let write = CommandSpec::new(
        "Write",
        |command: &Val| Ok(of_note(command)?.account.clone()),
        |_: &Val, command: &Val, _: &_| {
            let command = of_note(command)?;
            Ok(Exit::Success(vec![note(
                "Written",
                &command.account,
                &command.text,
            )]))
        },
        |_: &Val, _: &[Val], _: &Val| Ok(note("Ok", "", "")),
    );
    let mirror: PolicyHandler = Rc::new(|_, cx, trigger: TriggerVal| {
        Box::pin(async move {
            let copy = note(
                "Write",
                &trigger.key,
                trigger.envelope.envelope().command_id,
            );
            drop(cx.send_val(copy).await);
        })
    });
    ModelSpec::new("Mirrored")
        .aggregate(
            AggregateSpec::new(
                "Account",
                note("Notes", "", ""),
                |_: &mut Val, _: &Val, _: &_| Ok(()),
            )
            .events(["Written"])
            .command(write),
        )
        .policy(
            PolicySpec::new("Mirror", move |_| Ok(mirror.clone())).source(
                PolicySourceSpec::new(account()).keys(|trigger: &TriggerVal| {
                    Ok(if trigger.source.key() == "a-1" {
                        vec![To::key(format!(
                            "copy-of-{}",
                            trigger.envelope.envelope().correlation_id
                        ))]
                    } else {
                        Vec::new()
                    })
                }),
            ),
        )
        .view(
            ViewSpec::new("Flows")
                .initial(note("Folded", "", ""))
                .source(
                    ViewSourceSpec::new(account())
                        .keys(|delivered: &DeliveryVal<'_>| {
                            Ok(vec![To::key(delivered.envelope.correlation_id)])
                        })
                        .fold(|state: &mut Val, folding: &FoldVal<'_>| {
                            *state = note("Folded", folding.key, folding.envelope.command_id);
                            Ok(())
                        }),
                ),
        )
        .build()
        .expect("the model is well defined")
}

#[test]
fn a_trigger_a_delivery_and_a_fold_carry_their_events_command_and_flow() {
    let policy_sent = "policy Mirror [copy-of-story:1] ← Written (Account/a-1#1):1";
    DynScenario::new()
        .when(note("Write", "a-1", "hello"))
        .then(
            &StreamRef::aggregate("Account", "a-1"),
            [note("Written", "a-1", "hello")],
        )
        // The policy was told the story command's id, and keyed by its flow.
        .then(
            &StreamRef::aggregate("Account", "copy-of-story:1"),
            [note("Written", "copy-of-story:1", "story:1")],
        )
        // Both writes are one flow: the view keyed them together, and folded
        // the policy's write last, with its own command id.
        .view(
            "Flows",
            "story:1",
            Check::equals(note("Folded", "story:1", policy_sent)),
        )
        .outcome(&Story::new(mirrored()))
        .expect("the story passes");
}

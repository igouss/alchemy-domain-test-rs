//! What the steps about commands hold: the command a `when` sends, and how
//! a `given` commits its events.

use crate::aggregate::{Command, CommandIdReused};
use crate::dynamic::{Key, Name, StreamRef, Val};
use crate::model::Services;
use crate::runtime::{Inner, SendMeta, Shared, Undecided, send};
use crate::story::{Dialect, ExpectedEvents};

use super::clip;
use std::fmt::Debug;

/// The command a `when` is about to send, as [`Scenario::provide_with`](crate::story::Scenario::provide_with) sees it.
#[derive(Debug, Clone, Copy)]
pub struct Sent<'a> {
    /// The command's name: its type's, or a dynamic command's tag.
    pub command: &'a str,
    /// The streams the command is for: its instance's, or each one its
    /// decision reads, in the order the decision names them.
    pub targets: &'a [StreamRef],
    pub(in crate::story) payload: &'a Val,
}

#[derive(Clone)]
pub(crate) enum Outcome {
    /// With the reply.
    Accepted(Val),
    /// With the rejection.
    Rejected(Val),
}

/// A command as a step or an action sends it: its name, what the model
/// knows it by, and its value. Its `Debug` form is the value's.
#[derive(Clone)]
pub(crate) struct Sending {
    pub name: Name,
    pub key: Key,
    pub command: Val,
}

impl Sending {
    /// A command of type `C`.
    pub(crate) fn of<C: Command>(command: C) -> Sending {
        Sending {
            name: Name::of_static(C::NAME),
            key: Key::of::<C>(),
            command: Val::new(command),
        }
    }

    /// A command of a model defined at run time: its tag names it, as
    /// upstream names a command by its `_tag`.
    pub(crate) fn named(command: Val) -> Sending {
        let name = Name::new(command.tag());
        Sending {
            key: Key::Named(name.clone()),
            name,
            command,
        }
    }

    /// Send it to what decides it, under an id, with the services given:
    /// how it ended, or why it could not be decided. What it sends under
    /// the id tells it apart from another command, as upstream's story
    /// names the id of every command it sends.
    pub(crate) fn send(
        &self,
        rt: &Shared,
        command_id: &str,
        services: &Services,
    ) -> Result<Result<Outcome, CommandIdReused>, Undecided> {
        // A story's command starts a flow, named after it, and a trace
        // (or continues the span the story runs in).
        let story_span = rt.borrow().telemetry.story_span().cloned();
        let decided = send(
            rt,
            &self.key,
            &self.name,
            self.command.clone(),
            SendMeta::new(command_id, None, story_span).named(&self.command),
            services,
        )?;
        Ok(decided.map(|decided| match decided {
            Ok(receipt) => Outcome::Accepted(receipt.reply),
            Err(rejection) => Outcome::Rejected(rejection),
        }))
    }
}

impl Debug for Sending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Debug::fmt(&self.command, f)
    }
}

/// Commits a `given` step's events on the instance of the model's aggregate
/// at the place given: how many events it holds after, or why it committed none.
pub(in crate::story) type CommitGiven = dyn Fn(&mut Inner, usize) -> Result<usize, String>;

/// The events a `then` expects, on one line of a report.
pub(in crate::story) fn shown_events(dialect: &dyn Dialect, events: &ExpectedEvents) -> String {
    if events.is_nothing() {
        "nothing new".to_string()
    } else {
        clip(&events.brief(dialect), 80)
    }
}

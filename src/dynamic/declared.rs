//! Sets of tags a block declares: the events it records, emits, takes or
//! changes (`Tags`). What a command declares it decides, the events it
//! records and the rejections it refuses with (upstream's `events` and
//! `rejects`), the request contexts it is sent with, and the judgement of
//! what its decider answered against them (upstream's `judge`, internal.ts,
//! and the decision kit's checks, Kernel.ts).

use super::{ServiceKey, Val};
use crate::block::Name;
use crate::context::{ContextKey, sent_without, unprovided};
use crate::message::Defect;
use crate::model::Services;
use std::collections::BTreeSet;
use std::fmt;

/// The tags of the events (or rejections) a block declares: `Any` when it
/// declares none, as a typed block, whose types declare them, does not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tags {
    #[default]
    Any,
    Only(BTreeSet<Name>),
}

impl Tags {
    /// No tag.
    pub(crate) fn none() -> Tags {
        Tags::Only(BTreeSet::new())
    }

    /// The tags either holds.
    #[must_use]
    pub(crate) fn or(&self, other: &Tags) -> Tags {
        match (self, other) {
            (Tags::Any, _) | (_, Tags::Any) => Tags::Any,
            (Tags::Only(one), Tags::Only(two)) => Tags::Only(one | two),
        }
    }

    /// Exactly `tags`.
    pub(crate) fn of<N: Into<Name>>(tags: impl IntoIterator<Item = N>) -> Tags {
        Tags::Only(tags.into_iter().map(Into::into).collect())
    }

    /// Whether it holds `tag`.
    pub(crate) fn holds(&self, tag: &str) -> bool {
        match self {
            Tags::Any => true,
            Tags::Only(tags) => tags.iter().any(|known| known == tag),
        }
    }

    /// The tags both hold.
    #[must_use]
    pub(crate) fn and(&self, other: &Tags) -> Tags {
        match (self, other) {
            (Tags::Any, tags) | (tags, Tags::Any) => tags.clone(),
            (Tags::Only(one), Tags::Only(two)) => Tags::Only(one & two),
        }
    }

    /// The tags it holds, unless it holds every one.
    pub(crate) fn listed(&self) -> Option<&BTreeSet<Name>> {
        match self {
            Tags::Any => None,
            Tags::Only(tags) => Some(tags),
        }
    }

    /// Whether it holds no tag.
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Tags::Only(tags) if tags.is_empty())
    }
}

/// The events a command records and the rejections it refuses with, as it
/// declares them (each `Any` when it does not), and the request contexts
/// it is sent with (none when it declares none).
#[derive(Clone, Default)]
pub(crate) struct Declares {
    pub(crate) events: Tags,
    pub(crate) rejects: Tags,
    pub(crate) context: Vec<ContextKey>,
}

impl Declares {
    /// What of `services` the command is sent with: each request context it
    /// declares, and every service named at run time (a model defined at run
    /// time declares none). Its rules read no other, as its `decide` can't.
    pub(crate) fn serving(&self, services: &Services) -> Services {
        services.only(|key| {
            matches!(key, ServiceKey::Named(_))
                || self.context.iter().any(|context| context.key == *key)
        })
    }

    /// Whether `command` was sent with `services` that hold every request
    /// context it declares; or how it dies, sent without one.
    pub(crate) fn sent(&self, command: &Name, services: &Services) -> Result<(), Defect> {
        match unprovided(&self.context, services) {
            Some(missing) => Err(sent_without(command, missing)),
            None => Ok(()),
        }
    }

    /// Whether `command` (decided by `decider`) declares `rejection`.
    pub(crate) fn rejection(
        &self,
        decider: &Name,
        command: &Name,
        rejection: &Val,
    ) -> Result<(), UndeclaredDecision> {
        Self::judge(&self.rejects, decider, command, rejection, Listed::Rejects)
    }

    /// Whether `command` (decided by `decider`) declares `event`.
    pub(crate) fn event(
        &self,
        decider: &Name,
        command: &Name,
        event: &Val,
    ) -> Result<(), UndeclaredDecision> {
        Self::judge(&self.events, decider, command, event, Listed::Events)
    }

    fn judge(
        declared: &Tags,
        decider: &Name,
        command: &Name,
        returned: &Val,
        list: Listed,
    ) -> Result<(), UndeclaredDecision> {
        if declared.holds(returned.tag()) {
            return Ok(());
        }
        Err(UndeclaredDecision {
            decider: decider.clone(),
            command: command.clone(),
            returned: returned.tag().to_string(),
            list,
        })
    }
}

/// The list of a command's declaration an answer is not in.
#[derive(Clone, Copy, Debug)]
enum Listed {
    Events,
    Rejects,
}

/// What a decider answered that its command does not declare: upstream's
/// `UndeclaredDecision` (DefinitionError.ts), a defect of what sent the
/// command. Nothing it recorded commits.
#[derive(Clone, Debug)]
pub(crate) struct UndeclaredDecision {
    /// The aggregate that decided it, or the decision.
    decider: Name,
    command: Name,
    /// The tag of the event or rejection.
    returned: String,
    list: Listed,
}

impl fmt::Display for UndeclaredDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = match self.list {
            Listed::Events => "events",
            Listed::Rejects => "rejects",
        };
        write!(
            f,
            "DefinitionError: {}.decide.{} returned '{}', which {} does not declare in {list}",
            self.decider, self.command, self.returned, self.command
        )
    }
}

/// What a decision answered that is not an event recorded on an instance it
/// read: upstream's `UnreadRecord` (DefinitionError.ts), a defect of what
/// sent the command. Nothing it recorded commits.
#[derive(Clone, Debug)]
pub(crate) struct UnreadRecord {
    pub(crate) decision: Name,
    /// How what it answered reads.
    pub(crate) returned: String,
}

impl fmt::Display for UnreadRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DefinitionError: {} returned {}, which is not an event recorded with a read instance's `record`",
            self.decision, self.returned
        )
    }
}

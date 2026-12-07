//! Invariants enforced as a command commits, in a run told to enforce them
//! (`Story::enforce_invariants`, `HostBuilder::enforce_invariants`): before
//! anything commits, the state a command's events would leave each instance
//! in is held to its aggregate's invariants, and a command that would break
//! one records nothing and dies.

use crate::aggregate::Envelope;
use crate::dynamic::{Fault, Name, StreamRef, Val};
use crate::runtime::Rules;
use crate::verify::RuleId;
use std::fmt;
use std::rc::Rc;

use super::{Deciding, Undecided};

/// A command whose events would leave an instance breaking one of its
/// aggregate's invariants, in a run that enforces them: nothing it decided
/// was committed.
#[derive(Clone, Debug)]
pub(crate) struct BreaksInvariant {
    /// The command, by its name.
    command: Name,
    /// The instance its events would leave so.
    stream: StreamRef,
    /// The invariant they would break.
    invariant: RuleId,
}

/// As a failed step and a died task say it, as a refused rewrite says it.
impl fmt::Display for BreaksInvariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} would leave {} breaking its invariant '{}'",
            self.command,
            self.stream,
            self.invariant.rule()
        )
    }
}

/// The events a command would record on one instance: its aggregate's
/// place in the model, its id, and the events, in order.
pub(super) struct Change<'a> {
    pub aggregate: usize,
    pub id: &'a str,
    pub events: &'a [Val],
}

impl Deciding<'_> {
    /// Hold what the command `command` would record to its aggregates'
    /// invariants, when the run enforces them: each instance it records an
    /// event on, in the state those events would leave it in. An instance it
    /// records nothing on is left as it is, whatever state it is in.
    ///
    /// # Errors
    /// The first invariant broken, in the order of `changes`, or a host
    /// callback's fault (of an `evolve` or an invariant), which halts the run.
    pub(super) fn enforce(&self, command: &Name, changes: &[Change<'_>]) -> Result<(), Undecided> {
        if self.rt.setup.wiring.rules != Rules::Enforced {
            return Ok(());
        }
        for change in changes {
            let spec = &self.model.aggregates[change.aggregate];
            if change.events.is_empty() || spec.invariants.is_empty() {
                continue;
            }
            let folded = self.would_leave(change);
            let state = self.rt.state_mut().host(folded)?;
            for invariant in &spec.invariants {
                let holds = (invariant.holds)(&state);
                if !self.rt.state_mut().host(holds)? {
                    return Err(BreaksInvariant {
                        command: command.clone(),
                        stream: StreamRef::aggregate(spec.name.clone(), change.id),
                        invariant: invariant.id.clone(),
                    }
                    .into());
                }
            }
        }
        Ok(())
    }

    /// The state a change would leave its instance in, folded as committing
    /// it folds it: each event with the envelope it would carry.
    fn would_leave(&self, change: &Change<'_>) -> Result<Val, Fault> {
        let spec = &self.model.aggregates[change.aggregate];
        let (mut state, version, stream): (Val, u64, Rc<str>) = {
            let inner = self.rt.state();
            let stream = inner.instance(change.aggregate, change.id).map_or_else(
                || {
                    StreamRef::aggregate(spec.name.clone(), change.id)
                        .to_string()
                        .into()
                },
                |instance| instance.stream.clone(),
            );
            (
                inner.state(self.model, change.aggregate, change.id),
                inner.version(change.aggregate, change.id),
                stream,
            )
        };
        let now = self.now();
        for (seq, event) in (version + 1..).zip(change.events) {
            let envelope = Envelope::new(
                change.id,
                &stream,
                seq,
                now,
                &self.cause.command_id,
                &self.cause.correlation_id,
            );
            (spec.evolve)(&mut state, event, &envelope)?;
        }
        Ok(state)
    }
}

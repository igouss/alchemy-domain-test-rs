//! A command at its aggregate's instance.

use crate::Cx;
use crate::Exit;
use crate::aggregate::{Commit, Receipt};
use crate::block::StreamRef;
use crate::dynamic::{Fault, StepVal};
use crate::runtime::{Provenance, Resource, Rules, StoredReceipt};

use super::invariants::Change;
use super::{Decided, Deciding, Undecided, traced};

impl Deciding<'_> {
    /// Decide a command on the instance `id` of the aggregate at
    /// `aggregate` (its command at `at`) and record what it decided.
    pub(super) fn on_aggregate(
        &self,
        aggregate: usize,
        at: usize,
        id: &str,
    ) -> Result<Decided, Undecided> {
        let rt = self.rt;
        let setup = &rt.setup;
        let spec = &self.model.aggregates[aggregate];
        let decider = &spec.commands[at];
        let stream = StreamRef::aggregate(spec.name.clone(), id);
        let (state, before) = {
            let mut inner = rt.state_mut();
            // Decided on, accepted or not: a read. What it commits is a write.
            inner.polling.access.read(Resource::Stream(stream.clone()));
            (inner.state(self.model, aggregate, id), inner.version(aggregate, id))
        };
        let before = rt.state_mut().host(i64::try_from(before).map_err(|_| {
            Fault::new(format!("{stream} holds more events than a version counts"))
        }))?;
        decider.declares.sent(&decider.name, self.services).map_err(Undecided::Died)?;
        let cx = Cx::traced(self.now(), &self.cause.command_id, self.services, self.span)
            .at_version(before);
        let answer = (decider.decide)(&state, self.command, &cx);
        // What its transitions compare the state after with, when a run holds
        // it to them; else the instance's state is folded in place as it commits.
        let held = setup.wiring.rules == Rules::Held && !spec.transitions.is_empty();
        let before = held.then_some(state);
        // Judged against what the command declares, before anything commits
        // (upstream's `judge`): the command dies with the first it does not.
        let declares = &decider.declares;
        let events = match rt.state_mut().host(answer)? {
            Exit::Success(events) => events,
            Exit::Failure(rejection) => {
                declares.rejection(&spec.name, &decider.name, &rejection)?;
                return Ok(Err(rejection));
            }
            Exit::Die(defect) => return Err(Undecided::Died(defect)),
        };
        for event in &events {
            declares.event(&spec.name, &decider.name, event)?;
        }
        // An event the aggregate does not store: the command dies with it.
        spec.stores(&events)?;
        // Events that would break an invariant, in a run that enforces them: so does it.
        self.enforce(&decider.name, &[Change { aggregate, id, events: &events }])?;
        let tags = traced::tags(self.span, &setup.telemetry, &events);
        let count = events.len() as u64;
        let (after, version) = {
            let mut inner = rt.state_mut();
            inner.record(setup, aggregate, id, events.clone(), self.cause, Provenance::Decided);
            let after = inner.state(self.model, aggregate, id);
            if let Some(before) = &before {
                let step = StepVal {
                    before,
                    after: &after,
                    command: self.command,
                    events: &events,
                    services: self.services,
                };
                inner.hold_step(&spec.transitions, &step, |state| format!("{stream} {state:?}"));
            }
            (after, inner.version(aggregate, id))
        };
        traced::committed(
            self.span,
            &setup.telemetry,
            &spec.name,
            &tags,
            Some(version),
            self.now(),
        );
        let reply = rt.state_mut().host((decider.reply)(&after, &events, self.command))?;
        // Kept by the id it was sent under: sent again, it answers this.
        let mut inner = rt.state_mut();
        if let Some(place) = inner.stream_at(self.model, &stream) {
            inner.streams[place].receipts.insert(
                self.cause.command_id.clone(),
                StoredReceipt {
                    version,
                    count,
                    reply: reply.clone(),
                    fingerprint: self.fingerprint.cloned(),
                },
            );
        }
        inner.compact_when_due(setup, aggregate, id, self.span);
        Ok(Ok(Receipt { reply, commits: vec![Commit { stream, version }], events }))
    }
}

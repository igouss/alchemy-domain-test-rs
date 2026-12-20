use crate::Cx;
use crate::Exit;
use crate::aggregate::{Commit, Receipt};
use crate::block::StreamRef;
use crate::dynamic::StepVal;
use crate::runtime::{Provenance, Resource, StoredReceipt};

use super::invariants::Change;
use super::{Decided, Deciding, Undecided, traced};

impl Deciding<'_> {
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
        let (state, before_version) = {
            // Decided on, accepted or not: a read. What it commits is a write.
            rt.read_access(Resource::Stream(stream.clone()));
            rt.state().instance_snapshot(self.model, aggregate, id)
        };
        decider.declares.sent(&decider.name, self.services).map_err(Undecided::Died)?;
        let cx = Cx::traced(self.now, &self.cause.command_id, self.services, self.span)
            .at_version(before_version);
        let answer = (decider.decide)(&state, self.command, &cx);
        let held = setup.wiring.rules.held && !spec.transitions.is_empty();
        // Judged against what the command declares, before anything commits
        // (upstream's `judge`): the command dies with the first it does not.
        let declares = &decider.declares;
        let events = match rt.host(answer)? {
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
        spec.stores(&events)?;
        self.enforce(
            &decider.name,
            &[Change {
                aggregate,
                id,
                stream: &stream,
                state: &state,
                version: before_version,
                events: &events,
            }],
        )?;
        let tags = traced::tags(self.span, &setup.telemetry, &events);
        let count = events.len() as u64;
        let (after, version) = {
            let mut inner = rt.state_mut();
            inner.record(rt, aggregate, id, &events, self.cause, Provenance::Decided);
            let (after, version) = inner.instance_snapshot(self.model, aggregate, id);
            if held {
                let step = StepVal {
                    before: &state,
                    after: &after,
                    command: self.command,
                    events: &events,
                    services: self.services,
                };
                inner.hold_step(rt, &spec.transitions, &step, |s| format!("{stream} {}", s.code()));
            }
            (after, version)
        };
        traced::committed(self.span, &setup.telemetry, &spec.name, &tags, Some(version), self.now);
        let reply = rt.host((decider.reply)(&after, &events, self.command))?;
        // Kept by the id it was sent under: sent again, it answers this.
        let mut inner = rt.state_mut();
        if let Some(&place) = inner.index[aggregate].get(id) {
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
        inner.compact_when_due(rt, aggregate, id, self.span);
        Ok(Ok(Receipt { reply, commits: vec![Commit { stream, version }], events }))
    }
}

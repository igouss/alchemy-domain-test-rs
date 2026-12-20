use crate::Cx;
use crate::aggregate::{Commit, Receipt};
use crate::block::StreamRef;
use crate::definition::BlockKind;
use crate::dynamic::{
    DecisionSpec, ReadsVal, RecordedOutcome, SlotVal, StepVal, UnreadRecord, Val,
};
use crate::model::ModelDef;
use crate::runtime::{Inner, Provenance, Resource, Run, StoredDecision};
use crate::vault::Unsealed;

use super::invariants::Change;
use super::{Decided, Deciding, Undecided, traced};

/// One distinct instance read by a decision, with its pre-commit snapshot.
struct ReadInstance {
    aggregate: usize,
    id: String,
    stream: StreamRef,
    state: Val,
    version: u64,
}

/// Read each instance a decision names, as it is now: one read per name,
/// and the place of each among the instances (two reads of one instance
/// are one instance).
fn read_all(
    inner: &Inner,
    rt: &Run,
    model: &ModelDef,
    at: usize,
    names: &[(crate::block::Name, String)],
) -> Result<ReadAll, Undecided> {
    let decision = &model.decisions[at];
    let mut reads = Vec::with_capacity(names.len());
    let mut instances: Vec<ReadInstance> = Vec::with_capacity(names.len());
    let mut of_read = Vec::with_capacity(names.len());
    for (aggregate, id) in names {
        // One it lists is the one it means; one it does not is found by its name.
        let listed = decision.aggregates.iter().find(|listed| listed.name() == aggregate);
        let found = match listed {
            Some(key) => model.aggregate_of(key),
            None => model
                .aggregate_index(aggregate)
                .ok_or_else(|| model.absent(BlockKind::Aggregate, aggregate)),
        };
        let a = found.map_err(|why| Undecided::Reads {
            decision: decision.command.clone(),
            aggregate: aggregate.clone(),
            why,
        })?;
        let place = if let Some(existing) =
            instances.iter().position(|inst| inst.aggregate == a && inst.id == *id)
        {
            rt.read_access(Resource::Stream(instances[existing].stream.clone()));
            existing
        } else {
            let stream = StreamRef::aggregate(model.aggregates[a].name.clone(), id.clone());
            rt.read_access(Resource::Stream(stream.clone()));
            let (state, version) = inner.instance_snapshot(model, a, id);
            instances.push(ReadInstance { aggregate: a, id: id.clone(), stream, state, version });
            instances.len() - 1
        };
        of_read.push(place);
        let inst = &instances[place];
        reads.push(SlotVal {
            stream: inst.stream.clone(),
            state: inst.state.clone(),
            version: inst.version,
        });
    }
    Ok(ReadAll { reads, instances, of_read })
}

/// Each thing a decision answered, in order: an event recorded on an
/// instance it read, and one its command declares, or the command dies with
/// it (upstream's decision kit, Kernel.ts). The events, by the read they are
/// recorded on.
fn judged(
    decision: &DecisionSpec,
    outcome: RecordedOutcome,
) -> Result<Vec<(usize, Val)>, Undecided> {
    match outcome {
        RecordedOutcome::Events(recorded) => {
            for (_, event) in &recorded {
                (decision.declares).event(&decision.command, &decision.command, event)?;
            }
            Ok(recorded)
        }
        RecordedOutcome::Stray { before, returned } => {
            for (_, event) in &before {
                (decision.declares).event(&decision.command, &decision.command, event)?;
            }
            Err(UnreadRecord { decision: decision.command.clone(), returned }.into())
        }
    }
}

/// What a decision read: one read per name, the instances read (each once,
/// with its pre-commit snapshot), and each read's place among them.
struct ReadAll {
    reads: Vec<SlotVal>,
    instances: Vec<ReadInstance>,
    of_read: Vec<usize>,
}

impl Deciding<'_> {
    /// What `decision` decided over `reads`, judged against what its command
    /// declares: the events it recorded, by the read they are recorded on, or
    /// its rejection.
    fn decided(
        &self,
        decision: &DecisionSpec,
        reads: Vec<SlotVal>,
    ) -> Result<Result<Vec<(usize, Val)>, Val>, Undecided> {
        (decision.declares).sent(&decision.command, self.services).map_err(Undecided::Died)?;
        let mut recording = ReadsVal::new(reads);
        let cx = Cx::traced(self.now, &self.cause.command_id, self.services, self.span);
        let decided = (decision.decide)(&mut recording, self.command, &cx);
        // The instances' states are folded in place as they commit.
        let outcome = recording.into_outcome();
        if let Err(rejection) = self.rt.host(decided)? {
            (decision.declares).rejection(&decision.command, &decision.command, &rejection)?;
            return Ok(Err(rejection));
        }
        judged(decision, outcome).map(Ok)
    }

    /// Whether what the decision recorded on each instance it read can
    /// commit: every instance's events are ones its aggregate stores, and, in
    /// a run that enforces invariants, leave it keeping them; or none
    /// commits. The command dies with the first that is not, in the order
    /// the decision read them. As upstream's Kernel checks them: an
    /// instance's events against what it declares, then for a value still
    /// plain.
    fn committable(
        &self,
        decision: &DecisionSpec,
        instances: &[ReadInstance],
        recorded: &[Vec<Val>],
    ) -> Result<(), Undecided> {
        for (inst, events) in instances.iter().zip(recorded) {
            self.model.aggregates[inst.aggregate].declares(events)?;
            Unsealed::check(events)?;
        }
        let changes: Vec<Change<'_>> = (instances.iter().zip(recorded))
            .map(|(inst, events)| Change {
                aggregate: inst.aggregate,
                id: &inst.id,
                stream: &inst.stream,
                state: &inst.state,
                version: inst.version,
                events,
            })
            .collect();
        self.enforce(&decision.command, &changes)
    }

    /// Hold the step to the decision's rules, when the run read the
    /// instances for them (`before`).
    fn held(
        &self,
        decision: &DecisionSpec,
        before: Option<&[SlotVal]>,
        after: &[SlotVal],
        events: &[Val],
    ) {
        if let Some(before) = before {
            let step =
                StepVal { before, after, command: self.command, events, services: self.services };
            let states = |reads: &[SlotVal]| {
                let each: Vec<String> = (reads.iter())
                    .map(|read| format!("{} {}", read.stream(), read.state().code()))
                    .collect();
                each.join(", ")
            };
            self.rt.state_mut().hold_step(self.rt, &decision.transitions, &step, states);
        }
    }

    /// Decide a decision's command: read every instance, decide, and commit each
    /// one's events, or none. Upstream's Kernel commits the instances in the
    /// order of their streams' names, and so does this.
    pub(super) fn on_decision(&self, at: usize) -> Result<Decided, Undecided> {
        let (rt, model, command) = (self.rt, self.model, self.command);
        let setup = &rt.setup;
        let decision = &model.decisions[at];
        let names = rt.host((decision.reads)(command))?;
        let ReadAll { reads, instances, of_read } = read_all(&rt.state(), rt, model, at, &names)?;
        // What its rules compare the instances after with, when a run holds it to them.
        let held = setup.wiring.rules.held;
        let read = (held && !decision.transitions.is_empty()).then(|| reads.clone());
        let log = match self.decided(decision, reads)? {
            Ok(log) => log,
            Err(rejection) => return Ok(Err(rejection)),
        };
        let events: Vec<Val> = log.iter().map(|(_, event)| event.clone()).collect();
        let tags = traced::tags(self.span, &setup.telemetry, &events);
        let mut recorded: Vec<Vec<Val>> = instances.iter().map(|_| Vec::new()).collect();
        // Each event's instance, and its place among that instance's events, in the order recorded.
        let mut placed: Vec<(usize, u64)> = Vec::new();
        for (read, event) in log {
            let instance = of_read[read];
            recorded[instance].push(event);
            placed.push((instance, recorded[instance].len() as u64));
        }
        self.committable(decision, &instances, &recorded)?;
        let mut order: Vec<usize> = (0..instances.len()).collect();
        order.sort_by_cached_key(|at| instances[*at].stream.to_string());
        let commits: Vec<Commit> = {
            let mut inner = rt.state_mut();
            order
                .into_iter()
                .map(|place| {
                    let inst = &instances[place];
                    let events = std::mem::take(&mut recorded[place]);
                    let has_events = !events.is_empty();
                    let version = if has_events {
                        let spec = &model.aggregates[inst.aggregate];
                        let decided = Provenance::Decided;
                        inner.record(rt, inst.aggregate, &inst.id, &events, self.cause, decided);
                        let (after_state, version) =
                            inner.instance_snapshot(model, inst.aggregate, &inst.id);
                        if held && !spec.transitions.is_empty() {
                            let step = StepVal {
                                before: &inst.state,
                                after: &after_state,
                                command,
                                events: &events,
                                services: self.services,
                            };
                            let stream = &inst.stream;
                            inner.hold_step(rt, &spec.transitions, &step, |state| {
                                format!("{stream} {}", state.code())
                            });
                        }
                        version
                    } else {
                        inst.version
                    };
                    let commit = Commit { stream: inst.stream.clone(), version };
                    if has_events {
                        inner.compact_when_due(rt, inst.aggregate, &inst.id, self.span);
                    }
                    commit
                })
                .collect()
        };
        traced::committed(self.span, &setup.telemetry, &decision.command, &tags, None, self.now);
        let after: Vec<SlotVal> = {
            let inner = rt.state();
            let snapshots: Vec<(Val, u64)> = instances
                .iter()
                .map(|inst| inner.instance_snapshot(model, inst.aggregate, &inst.id))
                .collect();
            of_read
                .iter()
                .map(|&place| {
                    let (state, version) = &snapshots[place];
                    SlotVal {
                        stream: instances[place].stream.clone(),
                        state: state.clone(),
                        version: *version,
                    }
                })
                .collect()
        };
        self.held(decision, read.as_deref(), &after, &events);
        let reply = rt.host((decision.reply)(&after, &events, command))?;
        // Kept by the id it was sent under: sent again, it answers this.
        let mut inner = rt.state_mut();
        let stream_at: Vec<Option<usize>> = instances
            .iter()
            .map(|inst| inner.index[inst.aggregate].get(&inst.id).copied())
            .collect();
        let at_events = placed
            .into_iter()
            .filter_map(|(instance, nth)| {
                Some((stream_at[instance]?, instances[instance].version + nth))
            })
            .collect();
        inner.decided[at].insert(
            self.cause.command_id.clone(),
            StoredDecision { commits: commits.clone(), at: at_events, reply: reply.clone() },
        );
        Ok(Ok(Receipt { reply, commits, events }))
    }
}

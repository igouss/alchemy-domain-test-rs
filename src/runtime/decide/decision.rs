//! A command at its decision, over the instances it reads.

use crate::Cx;
use crate::aggregate::{Commit, Receipt};
use crate::block::StreamRef;
use crate::definition::BlockKind;
use crate::dynamic::{DecisionSpec, Key, ReadsVal, SlotVal, StepVal, UnreadRecord, Val};
use crate::model::ModelDef;
use crate::runtime::{Inner, Provenance, Resource, Rules, StoredDecision};
use crate::vault::Unsealed;
use std::rc::Rc;

use super::invariants::Change;
use super::{Decided, Deciding, Undecided, traced};

/// Read each instance a decision names, as it is now: one read per name,
/// and the place of each among the instances (two reads of one instance
/// are one instance).
fn read_all(
    inner: &mut Inner,
    model: &ModelDef,
    at: usize,
    names: &[(crate::block::Name, String)],
) -> Result<ReadAll, Undecided> {
    let decision = &model.decisions[at];
    let mut reads = Vec::new();
    let mut instances: Vec<(usize, String)> = Vec::new();
    let mut of_read = Vec::new();
    for (aggregate, id) in names {
        // One it lists is the one it means; one it does not is found by its name.
        let listed = decision.aggregates.iter().find(|(listed, _)| listed == aggregate);
        let found = match listed {
            Some((name, ty)) => model.aggregate_of(&Key::of_spec(name, *ty)),
            None => model
                .aggregate_index(aggregate)
                .ok_or_else(|| model.absent(BlockKind::Aggregate, aggregate)),
        };
        let a = found.map_err(|why| Undecided::Reads {
            decision: decision.command.clone(),
            aggregate: aggregate.clone(),
            why,
        })?;
        let stream = StreamRef::aggregate(aggregate.clone(), id.clone());
        inner.polling.access.read(Resource::Stream(stream.clone()));
        let place = instances
            .iter()
            .position(|(other, known)| *other == a && known == id)
            .unwrap_or_else(|| {
                instances.push((a, id.clone()));
                instances.len() - 1
            });
        of_read.push(place);
        reads.push(SlotVal {
            stream,
            state: inner.state(model, a, id),
            version: inner.version(a, id),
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
    recorded: Vec<(usize, Val)>,
    stray: Option<(usize, String)>,
) -> Result<Vec<(usize, Val)>, Undecided> {
    let before = stray.as_ref().map_or(recorded.len(), |(before, _)| *before);
    for (_, event) in &recorded[..before] {
        (decision.declares).event(&decision.command, &decision.command, event)?;
    }
    match stray {
        Some((_, returned)) => {
            Err(UnreadRecord { decision: decision.command.clone(), returned }.into())
        }
        None => Ok(recorded),
    }
}

/// What a decision read: one read per name, the instances read (by
/// aggregate and id, each once), and each read's place among them.
struct ReadAll {
    reads: Vec<SlotVal>,
    instances: Vec<(usize, String)>,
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
        let mut recording = ReadsVal { reads, log: Rc::default(), stray: None };
        let cx = Cx::traced(self.now(), &self.cause.command_id, self.services, self.span);
        let decided = (decision.decide)(&mut recording, self.command, &cx);
        // The instances' states are folded in place as they commit.
        let ReadsVal { reads, log, stray } = recording;
        drop(reads);
        if let Err(rejection) = self.rt.state_mut().host(decided)? {
            (decision.declares).rejection(&decision.command, &decision.command, &rejection)?;
            return Ok(Err(rejection));
        }
        judged(decision, log.take(), stray).map(Ok)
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
        instances: &[(usize, String)],
        recorded: &[Vec<Val>],
    ) -> Result<(), Undecided> {
        for ((aggregate, _), events) in instances.iter().zip(recorded) {
            self.model.aggregates[*aggregate].declares(events)?;
            Unsealed::check(events)?;
        }
        let changes: Vec<Change<'_>> = (instances.iter().zip(recorded))
            .map(|((aggregate, id), events)| Change { aggregate: *aggregate, id, events })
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
                    .map(|read| format!("{} {:?}", read.stream(), read.state()))
                    .collect();
                each.join(", ")
            };
            self.rt.state_mut().hold_step(&decision.transitions, &step, states);
        }
    }

    /// Decide a decision's command: read every instance, decide, and commit each
    /// one's events, or none. Upstream's Kernel commits the instances in the
    /// order of their streams' names, and so does this.
    pub(super) fn on_decision(&self, at: usize) -> Result<Decided, Undecided> {
        let (rt, model, command) = (self.rt, self.model, self.command);
        let setup = &rt.setup;
        let decision = &model.decisions[at];
        let names = rt.state_mut().host((decision.reads)(command))?;
        let ReadAll { reads, instances, of_read } =
            read_all(&mut rt.state_mut(), model, at, &names)?;
        // What its rules compare the instances after with, when a run holds it to them.
        let rules = setup.wiring.rules;
        let held = rules == Rules::Held && !decision.transitions.is_empty();
        let read = held.then(|| reads.clone());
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
        let streams: Vec<StreamRef> = instances
            .iter()
            .map(|(a, id)| StreamRef::aggregate(model.aggregates[*a].name.clone(), id.clone()))
            .collect();
        let mut order: Vec<usize> = (0..instances.len()).collect();
        order.sort_by_cached_key(|at| streams[*at].to_string());
        let before: Vec<u64> = {
            let inner = rt.state();
            (instances.iter()).map(|(aggregate, id)| inner.version(*aggregate, id)).collect()
        };
        let commits: Vec<Commit> = {
            let mut inner = rt.state_mut();
            order
                .into_iter()
                .map(|at| {
                    let (aggregate, id) = &instances[at];
                    let events = std::mem::take(&mut recorded[at]);
                    let recorded = !events.is_empty();
                    if recorded {
                        let spec = &model.aggregates[*aggregate];
                        // What its transitions compare the state after with.
                        let before = (rules == Rules::Held && !spec.transitions.is_empty())
                            .then(|| inner.state(model, *aggregate, id));
                        let decided = Provenance::Decided;
                        inner.record(setup, *aggregate, id, events.clone(), self.cause, decided);
                        if let Some(before) = &before {
                            let step = StepVal {
                                before,
                                after: &inner.state(model, *aggregate, id),
                                command,
                                events: &events,
                                services: self.services,
                            };
                            let stream = &streams[at];
                            inner.hold_step(&spec.transitions, &step, |state| {
                                format!("{stream} {state:?}")
                            });
                        }
                    }
                    let commit = Commit {
                        stream: streams[at].clone(),
                        version: inner.version(*aggregate, id),
                    };
                    if recorded {
                        inner.compact_when_due(setup, *aggregate, id, self.span);
                    }
                    commit
                })
                .collect()
        };
        traced::committed(self.span, &setup.telemetry, &decision.command, &tags, None, self.now());
        let after = read_all(&mut rt.state_mut(), model, at, &names)?.reads;
        self.held(decision, read.as_deref(), &after, &events);
        let reply = rt.state_mut().host((decision.reply)(&after, &events, command))?;
        // Kept by the id it was sent under: sent again, it answers this.
        let mut inner = rt.state_mut();
        let stream_at: Vec<Option<usize>> =
            (streams.iter()).map(|stream| inner.stream_at(model, stream)).collect();
        let at_events = placed
            .into_iter()
            .filter_map(|(instance, nth)| Some((stream_at[instance]?, before[instance] + nth)))
            .collect();
        inner.decided.insert(
            (at, self.cause.command_id.clone()),
            StoredDecision { commits: commits.clone(), at: at_events, reply: reply.clone() },
        );
        Ok(Ok(Receipt { reply, commits, events }))
    }
}

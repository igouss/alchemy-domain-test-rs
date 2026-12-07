use crate::aggregate::Envelope;
use crate::dynamic::{
    AggregateSpec, DecisionSpec, Origin, SlotVal, StepVal, StreamRef, Unstorable, Val,
};
use crate::model::{ModelDef, World};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use super::{
    Cause, Delivery, DeliveryId, Inner, Instance, Moment, Provenance, Recorded, Resource, Rules,
    RunKey, RunStatus, Scheduled, Serial, Setup, SignalKey, Start, Task, TaskKey, TaskSpan,
    TaskState, Violation,
};

impl Inner {
    pub(super) fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    /// The next position in a projection key's input log.
    pub(crate) fn next_position(&mut self, projection: usize, key: &str) -> u64 {
        let positions = &mut self.positions[projection];
        if let Some(last) = positions.get_mut(key) {
            *last += 1;
            return *last;
        }
        positions.insert(key.to_string(), 1);
        1
    }

    /// The instance whose stream is `stream`, if it recorded anything.
    pub fn stream(&self, model: &ModelDef, stream: &StreamRef) -> Option<&Instance> {
        self.stream_at(model, stream).map(|at| &self.streams[at])
    }

    /// The place in `streams` of the instance whose stream is `stream`: a
    /// view key's stream is no instance's.
    pub fn stream_at(&self, model: &ModelDef, stream: &StreamRef) -> Option<usize> {
        let Origin::Aggregate(aggregate) = stream.origin() else {
            return None;
        };
        self.index[model.aggregate_index(aggregate)?]
            .get(stream.key())
            .copied()
    }

    /// An instance of the model's aggregate at `aggregate`, if it recorded anything.
    pub fn instance(&self, aggregate: usize, id: &str) -> Option<&Instance> {
        self.index[aggregate].get(id).map(|at| &self.streams[*at])
    }

    /// An instance's state: the initial state when it recorded nothing.
    pub fn state(&self, model: &ModelDef, aggregate: usize, id: &str) -> Val {
        self.instance(aggregate, id).map_or_else(
            || model.aggregates[aggregate].initial.clone(),
            |instance| instance.state.clone(),
        )
    }

    /// An instance's version: how many events it ever recorded.
    pub fn version(&self, aggregate: usize, id: &str) -> u64 {
        self.instance(aggregate, id)
            .map_or(0, |instance| instance.version)
    }

    /// Hold a stream's state, after a commit, against its aggregate's rules:
    /// `before` is its state before, kept when the aggregate has transitions.
    fn hold_rules(&mut self, spec: &AggregateSpec, at: usize, before: Option<&Val>) {
        let after = self.streams[at].state.clone();
        let name = self.streams[at].stream.clone();
        let mut holds = Vec::new();
        for rule in &spec.invariants {
            holds.push(((rule.holds)(&after), &rule.id, None));
        }
        if let Some(before) = before {
            for rule in &spec.transitions {
                holds.push(((rule.holds)(before, &after), &rule.id, Some(before)));
            }
        }
        for (held, rule, before) in holds {
            let held = match held {
                Ok(held) => held,
                Err(fault) => return self.fault(fault),
            };
            if !held {
                let detail = match before {
                    Some(before) => format!("{name} went from {before:?} to {after:?}"),
                    None => format!("{name} is {after:?}"),
                };
                self.violations.push(Violation {
                    rule: rule.clone(),
                    detail,
                });
            }
            *self.seen.entry(rule.clone()).or_default() += 1;
        }
    }

    /// Hold a step a decision took against its rules (its `transitions`),
    /// when the run holds commits to rules (`Verify`), as upstream's search
    /// does: only a step that recorded an event.
    pub(crate) fn hold_step(&mut self, rules: Rules, decision: &DecisionSpec, step: &StepVal<'_>) {
        if rules != Rules::Held || step.events.is_empty() {
            return;
        }
        for rule in &decision.transitions {
            match (rule.holds)(step) {
                Err(fault) => return self.fault(fault),
                Ok(true) => {}
                Ok(false) => {
                    let states = |reads: &[SlotVal]| {
                        let each: Vec<String> = (reads.iter())
                            .map(|read| format!("{} {:?}", read.stream(), read.state()))
                            .collect();
                        each.join(", ")
                    };
                    self.violations.push(Violation {
                        rule: rule.id.clone(),
                        detail: format!(
                            "{:?} went from {} to {}",
                            step.command,
                            states(step.before),
                            states(step.after)
                        ),
                    });
                }
            }
            *self.seen.entry(rule.id.clone()).or_default() += 1;
        }
    }

    /// Record events on an instance as history a story is given: fold them
    /// into its state, the views and the projections.
    ///
    /// # Errors
    /// The first event its aggregate does not store (one it does not
    /// declare, or one that holds a value still plain): then none is recorded.
    pub fn commit(
        &mut self,
        setup: &Setup,
        aggregate: usize,
        id: &str,
        events: Vec<Val>,
        cause: &Rc<Cause>,
    ) -> Result<(), Unstorable> {
        setup.model.aggregates[aggregate].stores(&events)?;
        self.record(setup, aggregate, id, events, cause, Provenance::Given);
        Ok(())
    }

    /// The index of an instance's stream, made empty if it has none yet.
    pub(super) fn instance_at(&mut self, model: &ModelDef, aggregate: usize, id: &str) -> usize {
        if let Some(at) = self.index[aggregate].get(id) {
            return *at;
        }
        let spec = &model.aggregates[aggregate];
        let source = StreamRef::aggregate(spec.name.clone(), id);
        self.streams.push(Instance {
            aggregate,
            stream: source.to_string().into(),
            source,
            state: spec.initial.clone(),
            events: Vec::new(),
            version: 0,
            compacted: 0,
            receipts: std::collections::HashMap::new(),
        });
        let at = self.streams.len() - 1;
        self.index[aggregate].insert(id.to_string(), at);
        at
    }

    /// Record events on an instance: fold them into its state, then deliver
    /// them. The events are ones the aggregate stores: its caller checked
    /// them all first.
    pub(super) fn record(
        &mut self,
        setup: &Setup,
        aggregate: usize,
        id: &str,
        events: Vec<Val>,
        cause: &Rc<Cause>,
        provenance: Provenance,
    ) {
        let spec = &setup.model.aggregates[aggregate];
        let at = self.instance_at(&setup.model, aggregate, id);
        let held = setup.wiring.rules == Rules::Held;
        let before = (held && !spec.transitions.is_empty()).then(|| self.streams[at].state.clone());
        let now = self.now;
        let mut deliveries = Vec::new();
        for event in events {
            let instance = &mut self.streams[at];
            let seq = instance.version + 1;
            let envelope = Envelope::new(
                id,
                &instance.stream,
                seq,
                now.into(),
                &cause.command_id,
                &cause.correlation_id,
            );
            if let Err(fault) = (spec.evolve)(&mut instance.state, &event, &envelope) {
                self.fault(fault);
                break;
            }
            instance.events.push(Recorded {
                event: event.clone(),
                seq,
                cause: cause.clone(),
                at: now,
            });
            instance.version = seq;
            self.commits.push((at, seq));
            deliveries.push(Delivery {
                id: Rc::new(DeliveryId::committed(instance.stream.clone(), seq)),
                provenance,
                source: instance.source.clone(),
                stream: instance.stream.clone(),
                seq,
                at: now,
                cause: cause.clone(),
                event,
                state: setup.unit.clone(),
            });
        }
        let stream = self.streams[at].source.clone();
        self.deliver(setup, deliveries);
        if held {
            self.hold_rules(spec, at, before.as_ref());
        }
        self.polling.access.write(Resource::Stream(stream));
    }

    /// Queue a task, running in `span` if it runs in one.
    pub fn spawn(
        &mut self,
        base: String,
        serial: Option<Serial>,
        key: TaskKey,
        span: Option<Rc<TaskSpan>>,
        start: Start,
    ) -> u64 {
        let id = self.next();
        let ticket = self.next();
        if let Some(span) = &span {
            span.hold();
        }
        self.tasks.insert(
            id,
            Task {
                label: base.clone(),
                base,
                serial,
                ticket,
                state: TaskState::Ready,
                key,
                turn: 0,
                span,
                start: Some(start),
            },
        );
        id
    }

    /// Let a task that waits for the story run again.
    pub fn wake(&mut self, id: u64) {
        let ticket = self.next();
        if let Some(task) = self.tasks.get_mut(&id) {
            task.state = TaskState::Ready;
            task.ticket = ticket;
        }
    }

    /// Complete a signal a saga run waits for (or will).
    pub fn signal(&mut self, signal: SignalKey, value: Val) {
        self.polling.access.write(Resource::Signal(signal.clone()));
        let waiting: Vec<u64> = (self.tasks.iter())
            .filter(|(_, task)| {
                matches!(&task.state, TaskState::Parked { signal: Some(waited), .. } if *waited == signal.signal)
                    && matches!(&task.key, TaskKey::Saga(run) if *run == signal.run)
            })
            .map(|(id, _)| *id)
            .collect();
        self.signals.insert(signal, value);
        for id in waiting {
            self.wake(id);
        }
    }

    /// Interrupt a saga run (upstream's engine `interrupt`): one running is
    /// marked, and woken where it waits, to stop there; one not started, or
    /// ended, is left as it is.
    pub(crate) fn interrupt(&mut self, run: &RunKey) {
        self.polling.access.write(Resource::Run(run.clone()));
        if !matches!(self.sagas.get(run), Some(RunStatus::Running))
            || !self.interrupts.insert(run.clone())
        {
            return;
        }
        let waiting: Vec<u64> = (self.tasks.iter())
            .filter(|(_, task)| matches!(&task.key, TaskKey::Saga(of) if of == run))
            .filter(|(_, task)| {
                matches!(task.state, TaskState::Parked { .. } | TaskState::External)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in waiting {
            self.wake(id);
        }
    }

    /// Record how a saga run ended, and wake the tasks waiting for it. An
    /// interrupted run that ends with its output ends interrupted: upstream's
    /// engine interrupts it as it exits (InMemoryWorkflows.ts), and only a
    /// death or a rejection outranks that (Workflows.ts `statusOf`).
    pub(crate) fn end_run(&mut self, run: &RunKey, status: RunStatus) {
        self.polling.access.write(Resource::Run(run.clone()));
        let interrupted = self.interrupts.remove(run);
        let status = match status {
            RunStatus::Ended(Ok(_)) if interrupted => RunStatus::Interrupted,
            status => status,
        };
        self.sagas.insert(run.clone(), status);
        let waiting: Vec<u64> = (self.run_waiters)
            .extract_if(.., |(waited, _)| waited == run)
            .map(|(_, task)| task)
            .collect();
        for id in waiting {
            if (self.tasks.get(&id))
                .is_some_and(|task| matches!(task.state, TaskState::Parked { .. }))
            {
                self.wake(id);
            }
        }
    }

    /// Move the clock forward by `by`, held at its last millisecond rather than past it.
    pub fn advance(&mut self, by: Duration) {
        self.now = self.now.saturating_add(by);
    }

    /// The earliest moment a scheduled command or a sleeping task is due, if any.
    pub fn next_due(&self) -> Option<Moment> {
        let sleeping = self.tasks.values().filter_map(|task| match task.state {
            TaskState::Parked { wake_at, .. } => wake_at,
            _ => None,
        });
        self.scheduled.iter().map(|s| s.at).chain(sleeping).min()
    }

    /// Queue the scheduled commands that are due, and wake the tasks whose wait is over.
    pub(super) fn fire_due(&mut self) {
        let now = self.now;
        let mut due: Vec<Scheduled> = self.scheduled.extract_if(.., |s| s.at <= now).collect();
        due.sort_by_key(|s| (s.at, s.order));
        for s in due {
            let key = TaskKey::Scheduled {
                stream: s.armed.stream,
                command_id: s.command_id,
            };
            let label = format!("scheduled {} as {}", s.name, s.armed.id);
            self.spawn(label, None, key, None, s.start);
        }
        let mut awake: Vec<(Moment, u64)> = (self.tasks.iter())
            .filter_map(|(id, task)| match task.state {
                TaskState::Parked {
                    wake_at: Some(at), ..
                } if at <= now => Some((at, *id)),
                _ => None,
            })
            .collect();
        awake.sort_unstable();
        for (_, id) in awake {
            self.wake(id);
        }
    }

    /// The first task queued whose state is one of these.
    pub(super) fn first(&self, state: impl Fn(&TaskState) -> bool) -> Option<u64> {
        let (id, _) = self.tasks.iter().find(|(_, task)| state(&task.state))?;
        Some(*id)
    }

    /// The tasks whose units can run now, by id, in the order they were queued.
    pub(super) fn ready(&self) -> Vec<(u64, &Task)> {
        // A serial key's tasks run one at a time: the first made runs first.
        let mut first: HashMap<&Serial, u64> = HashMap::new();
        for (id, task) in &self.tasks {
            if let Some(key) = &task.serial {
                first.entry(key).or_insert(*id);
            }
        }
        let mut ready: Vec<(u64, &Task)> = (self.tasks.iter())
            .filter(|(_, task)| matches!(task.state, TaskState::Ready))
            .filter(|(id, task)| (task.serial.as_ref()).is_none_or(|key| first[key] == **id))
            .map(|(id, task)| (*id, task))
            .collect();
        ready.sort_by_key(|(_, task)| task.ticket);
        ready
    }

    pub fn world<'a>(&'a self, model: &'a ModelDef) -> World<'a> {
        World { model, inner: self }
    }
}

impl Inner {
    /// The task being polled.
    ///
    /// # Panics
    /// When no task is: [`Effects`](crate::effects::Effects) kept after the handler they were handed
    /// to, and waited on outside the model's run (see `Effects`).
    pub(super) fn running(&self) -> u64 {
        match self.polling.task {
            Some(task) => task,
            None => panic!(
                "Effects were used outside the policy or saga run the model handed them to: they act only inside it"
            ),
        }
    }
}

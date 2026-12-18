use crate::Envelope;
use crate::Timestamp;
use crate::View;
use crate::block::{Origin, StreamRef};
use crate::dynamic::{AggregateSpec, StepVal, TransitionSpec, Unstorable, Val};
use crate::model::{ModelDef, NotInModel, World};
use crate::stream::{Entry, Stream, entries_of};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::{
    Cause, Delivery, DeliveryId, Inner, Instance, Provenance, Recorded, Resource, RunKey,
    RunStatus, Scheduled, Serial, Setup, SignalKey, Start, Task, TaskKey, TaskSpan, TaskState,
    Violation,
};

impl Inner {
    pub(super) fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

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
    pub(crate) fn stream(&self, model: &ModelDef, stream: &StreamRef) -> Option<&Instance> {
        self.stream_at(model, stream).map(|at| &self.streams[at])
    }

    /// The place in `streams` of the instance whose stream is `stream`: a
    /// view key's stream is no instance's.
    pub(crate) fn stream_at(&self, model: &ModelDef, stream: &StreamRef) -> Option<usize> {
        let Origin::Aggregate(aggregate) = stream.origin() else {
            return None;
        };
        self.index[model.aggregate_index(aggregate)?].get(stream.key()).copied()
    }

    /// An instance of the model's aggregate at `aggregate`, if it recorded anything.
    pub(crate) fn instance(&self, aggregate: usize, id: &str) -> Option<&Instance> {
        self.index[aggregate].get(id).map(|at| &self.streams[*at])
    }

    /// An instance's state: the initial state when it recorded nothing.
    pub(crate) fn state(&self, model: &ModelDef, aggregate: usize, id: &str) -> Val {
        self.instance(aggregate, id).map_or_else(
            || model.aggregates[aggregate].initial.clone(),
            |instance| instance.state.clone(),
        )
    }

    /// An instance's version: how many events it ever recorded.
    pub(crate) fn version(&self, aggregate: usize, id: &str) -> u64 {
        self.instance(aggregate, id).map_or(0, |instance| instance.version)
    }

    fn bump_seen(&mut self, id: &crate::verify::RuleId) {
        if let Some(count) = self.seen.get_mut(id) {
            *count += 1;
        } else {
            self.seen.insert(id.clone(), 1);
        }
    }

    fn hold_invariants(&mut self, spec: &AggregateSpec, at: usize) {
        let after = self.streams[at].state.clone();
        for rule in &spec.invariants {
            match (rule.holds)(&after) {
                Err(fault) => return self.fault(fault),
                Ok(true) => {}
                Ok(false) => self.violations.push(Violation {
                    rule: rule.id.clone(),
                    detail: format!("{} is {}", self.streams[at].stream, after.code()),
                }),
            }
            self.bump_seen(&rule.id);
        }
    }

    /// Hold a step to the transitions of what took it (an aggregate's, on
    /// one instance, or a decision's), as upstream's search does: only a step
    /// that recorded an event. `states` shows the states either side of it.
    pub(crate) fn hold_step<S: ?Sized>(
        &mut self,
        transitions: &[TransitionSpec<S>],
        step: &StepVal<'_, S>,
        states: impl Fn(&S) -> String,
    ) {
        if step.events.is_empty() {
            return;
        }
        for rule in transitions {
            match (rule.holds)(step) {
                Err(fault) => return self.fault(fault),
                Ok(true) => {}
                Ok(false) => self.violations.push(Violation {
                    rule: rule.id.clone(),
                    detail: format!(
                        "{} went from {} to {}",
                        step.command.code(),
                        states(step.before),
                        states(step.after)
                    ),
                }),
            }
            self.bump_seen(&rule.id);
        }
    }

    /// Record events on an instance as history a story is given: fold them
    /// into its state, the views and the projections.
    ///
    /// Fails at the first event its aggregate does not store (one it does not declare, or one that
    /// holds a value still plain): then none is recorded.
    pub(crate) fn commit(
        &mut self,
        setup: &Setup,
        aggregate: usize,
        id: &str,
        events: &[Val],
        cause: &Rc<Cause>,
    ) -> Result<(), Unstorable> {
        setup.model.aggregates[aggregate].stores(events)?;
        self.record(setup, aggregate, id, events, cause, Provenance::Given);
        Ok(())
    }

    /// The index of an instance's stream, made empty if it has none yet.
    pub(super) fn instance_at(&mut self, model: &ModelDef, aggregate: usize, id: &str) -> usize {
        if let Some(at) = self.index[aggregate].get(id) {
            return *at;
        }
        let spec = &model.aggregates[aggregate];
        let source = StreamRef::aggregate_str(spec.name.clone(), id);
        self.streams.push(Instance {
            aggregate,
            stream: source.to_string().into(),
            source,
            state: spec.initial.clone(),
            events: Vec::new(),
            version: 0,
            compacted: 0,
            receipts: super::FastMap::default(),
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
        events: &[Val],
        cause: &Rc<Cause>,
        provenance: Provenance,
    ) {
        let spec = &setup.model.aggregates[aggregate];
        let at = self.instance_at(&setup.model, aggregate, id);
        let now = self.now;
        let mut deliveries = Vec::with_capacity(events.len());
        for event in events {
            let instance = &mut self.streams[at];
            let seq = instance.version + 1;
            let envelope = Envelope::new(
                id,
                &instance.stream,
                seq,
                now,
                &cause.command_id,
                &cause.correlation_id,
            );
            if let Err(fault) = (spec.evolve)(&mut instance.state, event, &envelope) {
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
                event: event.clone(),
                state: setup.unit.clone(),
            });
        }
        let stream = self.streams[at].source.clone();
        self.deliver(setup, deliveries);
        if setup.wiring.rules.held {
            self.hold_invariants(spec, at);
        }
        self.polling.access.write(Resource::Stream(stream));
    }

    pub(crate) fn spawn(
        &mut self,
        base: Rc<str>,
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
                yielded: None,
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
    pub(crate) fn wake(&mut self, id: u64) {
        let ticket = self.next();
        if let Some(task) = self.tasks.get_mut(&id) {
            task.state = TaskState::Ready;
            task.ticket = ticket;
        }
    }

    /// Complete a signal a saga run waits for (or will).
    pub(crate) fn signal(&mut self, signal: SignalKey, value: Val) {
        self.polling.access.write(Resource::Signal(signal.clone()));
        let Self { tasks, counter, signals, .. } = self;
        for task in tasks.values_mut() {
            if matches!(&task.state, TaskState::Parked { signal: Some(waited), .. } if *waited == signal.signal)
                && matches!(&task.key, TaskKey::Saga(run) if *run == signal.run)
            {
                *counter += 1;
                task.state = TaskState::Ready;
                task.ticket = *counter;
            }
        }
        signals.insert(signal, value);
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
        let Self { tasks, counter, .. } = self;
        for task in tasks.values_mut() {
            if matches!(&task.key, TaskKey::Saga(of) if of == run)
                && matches!(task.state, TaskState::Parked { .. } | TaskState::External)
            {
                *counter += 1;
                task.state = TaskState::Ready;
                task.ticket = *counter;
            }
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
        let Self { run_waiters, tasks, counter, .. } = self;
        for (_, id) in run_waiters.extract_if(.., |(waited, _)| waited == run) {
            if let Some(task) = tasks.get_mut(&id)
                && matches!(task.state, TaskState::Parked { .. })
            {
                *counter += 1;
                task.state = TaskState::Ready;
                task.ticket = *counter;
            }
        }
    }

    /// Move the clock to `at`, once every batch the run holds is handed over
    /// at the time it was given.
    pub(crate) fn set_clock(&mut self, setup: &Setup, at: Timestamp) {
        self.hand_over(setup);
        self.now = at;
    }

    pub(crate) fn advance(&mut self, setup: &Setup, by: Duration) {
        self.set_clock(setup, self.now.saturating_add(by));
    }

    /// Whether nothing is left to react: no unit can run, and no call waits for its answer.
    pub(crate) fn quiet(&self) -> bool {
        self.calls.is_empty()
            && !self.tasks.values().any(|task| matches!(task.state, TaskState::Ready))
    }

    /// The earliest moment a scheduled command or a sleeping task is due, if any.
    pub(crate) fn next_due(&self) -> Option<Timestamp> {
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
            let key = TaskKey::Scheduled { stream: s.armed.stream, command_id: s.command_id };
            let label: Rc<str> = format!("scheduled {} as {}", s.name, s.armed.id).into();
            self.spawn(label, None, key, None, s.start);
        }
        let mut awake: Vec<(Timestamp, u64)> = (self.tasks.iter())
            .filter_map(|(id, task)| match task.state {
                TaskState::Parked { wake_at: Some(at), .. } if at <= now => Some((at, *id)),
                _ => None,
            })
            .collect();
        awake.sort_unstable();
        for (_, id) in awake {
            self.wake(id);
        }
    }

    pub(super) fn first(&self, state: impl Fn(&TaskState) -> bool) -> Option<u64> {
        let (id, _) = self.tasks.iter().find(|(_, task)| state(&task.state))?;
        Some(*id)
    }

    /// The tasks whose units can run now, by id, in the order they were queued.
    pub(super) fn ready(&self) -> Vec<(u64, &Task)> {
        let mut ready: Vec<(u64, &Task)> = Vec::new();
        // A serial key's tasks run one at a time: the first made runs first.
        let mut seen: Vec<&Serial> = Vec::new();
        for (id, task) in &self.tasks {
            if let Some(key) = &task.serial {
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
            }
            if matches!(task.state, TaskState::Ready) {
                ready.push((*id, task));
            }
        }
        if ready.len() > 1 {
            ready.sort_by_key(|(_, task)| task.ticket);
        }
        ready
    }

    pub(crate) fn view_state<V: View>(&self, key: &str) -> Option<&V::State> {
        self.views.get(V::NAME, key).and_then(|state| state.downcast_ref::<V::State>())
    }

    pub(crate) fn entries_at<St: Stream>(&self, key: &str) -> Vec<Entry<St>> {
        self.entries.get(St::NAME, key).map_or_else(Vec::new, |log| entries_of::<St>(log))
    }

    /// The model as it stands, each read of a block it does not hold kept in `misread`.
    pub(crate) fn world<'a>(
        &'a self,
        model: &'a ModelDef,
        misread: &'a Cell<Option<NotInModel>>,
    ) -> World<'a> {
        World::new(model, self, misread)
    }
}

impl Inner {
    /// The task being polled.
    ///
    /// # Panics
    /// When no task is: [`Effects`](crate::Effects) kept after the handler they were handed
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

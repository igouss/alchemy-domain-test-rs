use crate::Envelope;
use crate::Timestamp;
use crate::View;
use crate::block::{Name, Origin, StreamRef};
use crate::dynamic::{AggregateSpec, StepVal, TransitionSpec, Unstorable, Val};
use crate::model::{ModelDef, NotInModel, World};
use crate::stream::{Entry, Stream, entries_of};
use std::cell::OnceCell;
use std::collections::btree_map::Entry as BTreeEntry;
use std::rc::Rc;
use std::time::Duration;

use super::{
    Cause, Delivery, DeliveryId, FastSet, Inner, Instance, Provenance, Recorded, Resource, Run,
    RunKey, SagaEntry, SagaOutcome, ScheduleKey, ScheduleState, SignalKey, Start, Task, TaskKey,
    TaskSpan, TaskState, Violation, Wait,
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

    /// An instance's state and version: initial state and 0 when it recorded nothing.
    pub(crate) fn instance_snapshot(
        &self,
        model: &ModelDef,
        aggregate: usize,
        id: &str,
    ) -> (Val, u64) {
        self.instance(aggregate, id).map_or_else(
            || (model.aggregates[aggregate].initial.clone(), 0),
            |instance| (instance.state.clone(), instance.version),
        )
    }

    fn bump_seen(&mut self, id: &crate::verify::RuleId) {
        if let Some(count) = self.seen.get_mut(id) {
            *count += 1;
        } else {
            self.seen.insert(id.clone(), 1);
        }
    }

    fn hold_invariants(&mut self, rt: &Run, spec: &AggregateSpec, at: usize) {
        let after = self.streams[at].state.clone();
        for rule in &spec.invariants {
            match (rule.holds)(&after) {
                Err(fault) => return rt.fault(fault),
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
        rt: &Run,
        transitions: &[TransitionSpec<S>],
        step: &StepVal<'_, S>,
        states: impl Fn(&S) -> String,
    ) {
        if step.events.is_empty() {
            return;
        }
        for rule in transitions {
            match (rule.holds)(step) {
                Err(fault) => return rt.fault(fault),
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
        rt: &Run,
        aggregate: usize,
        id: &str,
        events: &[Val],
        cause: &Rc<Cause>,
    ) -> Result<(), Unstorable> {
        rt.setup.model.aggregates[aggregate].stores(events)?;
        self.record(rt, aggregate, id, events, cause, Provenance::Given);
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
        rt: &Run,
        aggregate: usize,
        id: &str,
        events: &[Val],
        cause: &Rc<Cause>,
        provenance: Provenance,
    ) {
        let setup = &rt.setup;
        let spec = &setup.model.aggregates[aggregate];
        let at = self.instance_at(&setup.model, aggregate, id);
        let now = rt.now();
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
                rt.fault(fault);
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
        self.deliver(rt, deliveries);
        if setup.wiring.rules.held
            && !(setup.wiring.rules.enforced && matches!(provenance, Provenance::Decided))
        {
            self.hold_invariants(rt, spec, at);
        }
        rt.write_access(Resource::Stream(stream));
    }

    pub(crate) fn spawn(
        &mut self,
        base: Rc<str>,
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
                state: TaskState::Ready { ticket },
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
            task.state = TaskState::Ready { ticket };
        }
    }

    /// Complete a signal a saga run waits for (or will).
    pub(crate) fn signal(&mut self, rt: &Run, signal: SignalKey, value: Val) {
        rt.write_access(Resource::Signal(signal.clone()));
        let Self { tasks, counter, signals, .. } = self;
        for task in tasks.values_mut() {
            if matches!(&task.state, TaskState::Parked(Wait { signal: Some(waited), .. }) if *waited == signal.signal)
                && matches!(&task.key, TaskKey::Saga(run) if *run == signal.run)
            {
                *counter += 1;
                task.state = TaskState::Ready { ticket: *counter };
            }
        }
        signals.insert(signal, value);
    }

    /// Interrupt a saga run (upstream's engine `interrupt`): one running is
    /// marked, and woken where it waits, to stop there; one not started, or
    /// ended, is left as it is.
    pub(crate) fn interrupt(&mut self, rt: &Run, run: &RunKey) {
        rt.write_access(Resource::Run(run.clone()));
        let Some(SagaEntry::Running { interrupted, .. }) = self.sagas.get_mut(run) else {
            return;
        };
        if std::mem::replace(interrupted, true) {
            return;
        }
        let Self { tasks, counter, .. } = self;
        for task in tasks.values_mut() {
            if matches!(&task.key, TaskKey::Saga(of) if of == run)
                && matches!(task.state, TaskState::Parked(_) | TaskState::External)
            {
                *counter += 1;
                task.state = TaskState::Ready { ticket: *counter };
            }
        }
    }

    /// Record how a saga run ended, and wake the tasks waiting for it. An
    /// interrupted run that ends with its output ends interrupted: upstream's
    /// engine interrupts it as it exits (InMemoryWorkflows.ts), and only a
    /// death or a rejection outranks that (Workflows.ts `statusOf`).
    pub(crate) fn end_run(&mut self, rt: &Run, run: &RunKey, outcome: SagaOutcome) {
        rt.write_access(Resource::Run(run.clone()));
        let waiters = match self.sagas.entry(run.clone()) {
            BTreeEntry::Occupied(mut occupied) => {
                let interrupted =
                    matches!(occupied.get(), SagaEntry::Running { interrupted: true, .. });
                let outcome = match outcome {
                    SagaOutcome::Ended(Ok(_)) if interrupted => SagaOutcome::Interrupted,
                    outcome => outcome,
                };
                match std::mem::replace(occupied.get_mut(), SagaEntry::Finished(outcome)) {
                    SagaEntry::Running { waiters, .. } | SagaEntry::Unstarted { waiters } => {
                        waiters
                    }
                    SagaEntry::Finished(_) => Vec::new(),
                }
            }
            BTreeEntry::Vacant(vacant) => {
                vacant.insert(SagaEntry::Finished(outcome));
                Vec::new()
            }
        };
        let Self { tasks, counter, .. } = self;
        for id in waiters {
            if let Some(task) = tasks.get_mut(&id)
                && matches!(task.state, TaskState::Parked(_))
            {
                *counter += 1;
                task.state = TaskState::Ready { ticket: *counter };
            }
        }
    }

    /// Remove pending stubbed calls and saga waiters registered by `task`.
    pub(crate) fn drop_task_waits(&mut self, task: u64) {
        let Self { calls, call_answers, sagas, .. } = self;
        calls.retain(|call| {
            if call.how.task == task {
                call_answers.remove(&call.how.id);
                false
            } else {
                true
            }
        });
        sagas.retain(|_, entry| match entry {
            SagaEntry::Unstarted { waiters } => {
                waiters.retain(|waiting| *waiting != task);
                !waiters.is_empty()
            }
            SagaEntry::Running { waiters, .. } => {
                waiters.retain(|waiting| *waiting != task);
                true
            }
            SagaEntry::Finished(_) => true,
        });
    }

    /// Move the clock to `at`, once every batch the run holds is handed over
    /// at the time it was given.
    pub(crate) fn set_clock(&mut self, rt: &Run, at: Timestamp) {
        self.hand_over(rt);
        rt.set_now(at);
    }

    pub(crate) fn advance(&mut self, rt: &Run, by: Duration) {
        self.set_clock(rt, rt.now().saturating_add(by));
    }

    /// Whether nothing is left to react: no unit can run, and no call waits for its answer.
    pub(crate) fn quiet(&self) -> bool {
        self.calls.is_empty()
            && !self.tasks.values().any(|task| matches!(task.state, TaskState::Ready { .. }))
    }

    /// The earliest moment a scheduled command or a sleeping task is due, if any.
    pub(crate) fn next_due(&self) -> Option<Timestamp> {
        let sleeping = self.tasks.values().filter_map(|task| match task.state {
            TaskState::Parked(Wait { wake_at, .. }) => wake_at,
            _ => None,
        });
        let pending = self.schedules.values().filter_map(|slot| match slot.state {
            ScheduleState::Pending { .. } => Some(slot.at),
            ScheduleState::Fired | ScheduleState::Executed | ScheduleState::Cancelled => None,
        });
        pending.chain(sleeping).min()
    }

    /// Queue the scheduled commands that are due, and wake the tasks whose wait is over.
    pub(super) fn fire_due(&mut self, rt: &Run) {
        let now = rt.now();
        let mut due: Vec<(Timestamp, u64, ScheduleKey, Rc<str>, String, Start)> = Vec::new();
        for (armed, slot) in &mut self.schedules {
            if slot.at <= now
                && matches!(slot.state, ScheduleState::Pending { .. })
                && let ScheduleState::Pending { order, name, start } =
                    std::mem::replace(&mut slot.state, ScheduleState::Fired)
            {
                due.push((slot.at, order, armed.clone(), slot.command_id.clone(), name, start));
            }
        }
        due.sort_by_key(|(at, order, ..)| (*at, *order));
        for (_, _, armed, command_id, name, start) in due {
            let key = TaskKey::Scheduled { stream: armed.stream, command_id };
            let label: Rc<str> = format!("scheduled {name} as {}", armed.id).into();
            self.spawn(label, key, None, start);
        }
        let mut awake: Vec<(Timestamp, u64)> = (self.tasks.iter())
            .filter_map(|(id, task)| match task.state {
                TaskState::Parked(Wait { wake_at: Some(at), .. }) if at <= now => Some((at, *id)),
                _ => None,
            })
            .collect();
        awake.sort_unstable();
        for (_, id) in awake {
            self.wake(id);
        }
    }

    pub(super) fn first(&self, mut state: impl FnMut(&TaskState) -> bool) -> Option<u64> {
        let (id, _) = self.tasks.iter().find(|(_, task)| state(&task.state))?;
        Some(*id)
    }

    /// The tasks whose units can run now, by id, in the order they were queued.
    pub(super) fn ready(&self) -> Vec<(u64, &Task)> {
        let mut ready: Vec<(u64, u64, &Task)> = Vec::new();
        // A serial key's tasks run one at a time: the first made runs first.
        let mut seen: FastSet<(&Name, &str)> = FastSet::default();
        for (id, task) in &self.tasks {
            if let Some(serial) = task.key.serial()
                && !seen.insert(serial)
            {
                continue;
            }
            if let TaskState::Ready { ticket } = task.state {
                ready.push((*id, ticket, task));
            }
        }
        if ready.len() > 1 {
            ready.sort_by_key(|&(_, ticket, _)| ticket);
        }
        ready.into_iter().map(|(id, _, task)| (id, task)).collect()
    }

    pub(crate) fn view_state<V: View>(&self, key: &str) -> Option<&V::State> {
        self.views.get(V::NAME, key).and_then(|view| view.state.downcast_ref::<V::State>())
    }

    pub(crate) fn entries_at<St: Stream>(&self, key: &str) -> Vec<Entry<St>> {
        self.entries.get(St::NAME, key).map_or_else(Vec::new, |log| entries_of::<St>(&log.entries))
    }

    /// The model as it stands, each read of a block it does not hold kept in `misread`.
    pub(crate) fn world<'a>(
        &'a self,
        model: &'a ModelDef,
        now: Timestamp,
        misread: &'a OnceCell<NotInModel>,
    ) -> World<'a> {
        World::new(model, self, now, misread)
    }
}

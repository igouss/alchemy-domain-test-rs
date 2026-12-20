use crate::Timestamp;
use crate::dynamic::{Fault, Val};
use crate::model::ModelDef;
use crate::vault::Vault;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use super::{
    AccessSet, FastMap, Handlers, Inner, KeyedMap, LocalFut, Note, Resource, RewriteJournal,
    RunTelemetry, Shared, Unbuilt, Wiring,
};

/// What the task being polled said and did in its poll.
pub(crate) struct ActivePoll {
    pub task: u64,
    pub note: Option<Note>,
    /// A real call of the task is still in flight.
    pub external: bool,
    pub access: Option<AccessSet>,
}

/// What a run is given: none of it changes while it runs.
pub(crate) struct Setup {
    pub model: Rc<ModelDef>,
    pub wiring: Rc<Wiring>,
    pub handlers: Handlers,
    pub telemetry: Rc<RunTelemetry>,
    /// `()`, the state an aggregate's event carries to its consumers.
    pub unit: Val,
}

pub(crate) struct Run {
    state: RefCell<Inner>,
    now: Cell<Timestamp>,
    polling: RefCell<Option<ActivePoll>>,
    /// The first fault of a host callback: the run halts at its next check point.
    fault: RefCell<Option<Fault>>,
    pub setup: Setup,
}

impl Run {
    pub(crate) fn state(&self) -> Ref<'_, Inner> {
        self.state.borrow()
    }

    pub(crate) fn state_mut(&self) -> RefMut<'_, Inner> {
        self.state.borrow_mut()
    }

    pub(crate) fn now(&self) -> Timestamp {
        self.now.get()
    }

    pub(crate) fn set_now(&self, at: Timestamp) {
        self.now.set(at);
    }

    /// Note a host callback's fault: the first one halts the run at its next
    /// check point.
    pub(crate) fn fault(&self, fault: Fault) {
        let mut slot = self.fault.borrow_mut();
        if slot.is_none() {
            *slot = Some(fault);
        }
    }

    pub(crate) fn faulted(&self) -> Option<Fault> {
        self.fault.borrow().clone()
    }

    pub(crate) fn has_fault(&self) -> bool {
        self.fault.borrow().is_some()
    }

    pub(crate) fn take_fault(&self) -> Option<Fault> {
        self.fault.borrow_mut().take()
    }

    /// What a host callback answered, or its fault, which halts the run.
    pub(crate) fn host<T>(&self, answer: Result<T, Fault>) -> Result<T, Fault> {
        answer.inspect_err(|fault| self.fault(fault.clone()))
    }

    /// What a host callback answered, or nothing once it faulted.
    pub(crate) fn answered<T>(&self, answer: Result<T, Fault>) -> Option<T> {
        self.host(answer).ok()
    }

    pub(crate) fn read_access(&self, resource: Resource) {
        if let Some(active) = self.polling.borrow_mut().as_mut()
            && let Some(access) = active.access.as_mut()
        {
            access.read(resource);
        }
    }

    pub(crate) fn read_access_with(&self, make: impl FnOnce() -> Resource) {
        if let Some(active) = self.polling.borrow_mut().as_mut()
            && let Some(access) = active.access.as_mut()
        {
            access.read(make());
        }
    }

    pub(crate) fn write_access(&self, resource: Resource) {
        if let Some(active) = self.polling.borrow_mut().as_mut()
            && let Some(access) = active.access.as_mut()
        {
            access.write(resource);
        }
    }

    pub(crate) fn write_access_with(&self, make: impl FnOnce() -> Resource) {
        if let Some(active) = self.polling.borrow_mut().as_mut()
            && let Some(access) = active.access.as_mut()
        {
            access.write(make());
        }
    }

    /// The task being polled.
    ///
    /// # Panics
    /// When no task is: [`Effects`](crate::Effects) kept after the handler they were handed
    /// to, and waited on outside the model's run (see `Effects`).
    pub(crate) fn running_task(&self) -> u64 {
        match self.polling.borrow().as_ref() {
            Some(active) => active.task,
            None => panic!(
                "Effects were used outside the policy or saga run the model handed them to: they act only inside it"
            ),
        }
    }

    pub(super) fn begin_poll(&self, task: u64, tracks: bool) {
        *self.polling.borrow_mut() = Some(ActivePoll {
            task,
            note: None,
            external: false,
            access: tracks.then(AccessSet::default),
        });
    }

    pub(super) fn finish_poll(&self) -> Option<ActivePoll> {
        self.polling.borrow_mut().take()
    }

    /// Record why the running task is returning `Pending`, merging with other
    /// branches paused in the same poll.
    ///
    /// # Panics
    /// When no task is being polled.
    pub(super) fn note(&self, note: Note) {
        let mut polling = self.polling.borrow_mut();
        let active = polling.as_mut().unwrap_or_else(|| {
            panic!(
                "Effects were used outside the policy or saga run the model handed them to: they act only inside it"
            )
        });
        active.note = Some(match active.note.take() {
            Some(said) => said.merge(note),
            None => note,
        });
    }

    pub(super) fn mark_external(&self) {
        if let Some(active) = self.polling.borrow_mut().as_mut() {
            active.external = true;
        }
    }

    /// Take a terminal note (`Died` or `Interrupted`) from the active poll,
    /// clearing `external` and returning the task id alongside it.
    pub(super) fn take_cut_note(&self) -> Option<(u64, Note)> {
        let mut polling = self.polling.borrow_mut();
        let active = polling.as_mut()?;
        match active.note.take() {
            Some(note @ (Note::Died(_) | Note::Interrupted)) => {
                active.external = false;
                Some((active.task, note))
            }
            other => {
                active.note = other;
                None
            }
        }
    }
}

/// The one owner of a run, and of the futures of the tasks that run in it: a
/// task's future holds the run, and the run holds no future. Dropping
/// the owner ends the run: every span still open ends as interrupted, then
/// the tasks go, and with them the run.
pub(crate) struct Runtime {
    run: Shared,
    /// The future of each task that has run and not ended, by its id.
    pub(super) running: RefCell<BTreeMap<u64, LocalFut>>,
}

impl std::ops::Deref for Runtime {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.run
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.run.setup.telemetry.close(self.run.now());
    }
}

/// Fails with the fault of a factory of the model's handlers, or the model refused as they
/// were built.
pub(crate) fn new_runtime(
    model: Rc<ModelDef>,
    wiring: Rc<Wiring>,
    now: Timestamp,
) -> Result<Runtime, Unbuilt> {
    let telemetry = RunTelemetry::new(wiring.instruments());
    let (handlers, projections) = Handlers::build(&model)?;
    let index = model.aggregates.iter().map(|_| FastMap::default()).collect();
    let decided = model.decisions.iter().map(|_| FastMap::default()).collect();
    let positions = model.projections.iter().map(|_| FastMap::default()).collect();
    let journal = model.keeps_journal().then(RewriteJournal::default);
    let folded = model.keeps_folds().then(FastMap::default);
    let state = RefCell::new(Inner {
        streams: Vec::new(),
        index,
        commits: Vec::new(),
        decided,
        rewrites: FastMap::default(),
        journal,
        views: KeyedMap::new(),
        folded,
        vault: Vault::default(),
        entries: KeyedMap::new(),
        projections,
        positions,
        held: Vec::new(),
        tasks: BTreeMap::new(),
        counter: 0,
        calls: VecDeque::new(),
        call_answers: FastMap::default(),
        observed: Vec::new(),
        schedules: FastMap::default(),
        sagas: BTreeMap::new(),
        signals: FastMap::default(),
        deaths: Vec::new(),
        failures: Vec::new(),
        violations: Vec::new(),
        seen: FastMap::default(),
        repeated: Vec::new(),
    });
    let setup = Setup { model, wiring, handlers, telemetry, unit: Val::unit() };
    let run = Rc::new(Run {
        state,
        now: Cell::new(now),
        polling: RefCell::new(None),
        fault: RefCell::new(None),
        setup,
    });
    Ok(Runtime { run, running: RefCell::new(BTreeMap::new()) })
}

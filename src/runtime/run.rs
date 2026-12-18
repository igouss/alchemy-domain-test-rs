use crate::Timestamp;
use crate::dynamic::Val;
use crate::model::ModelDef;
use crate::vault::Vault;
use std::cell::{Ref, RefCell, RefMut};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use super::{
    FastMap, Handlers, Inner, KeyedMap, LocalFut, Polling, RunTelemetry, Shared, Unbuilt, Wiring,
};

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
        self.state().now
    }
}

/// The one owner of a run, and of the futures of the tasks it started: a
/// task holds the run it runs in, and the run holds none of them. Dropping
/// the owner ends the run: every span still open ends as interrupted, then
/// the tasks go, and with them the run.
pub(crate) struct Runtime {
    run: Shared,
    /// The future of each task that started and has not ended, by its id.
    pub(super) futures: RefCell<BTreeMap<u64, LocalFut>>,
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
    let telemetry = RunTelemetry::new(wiring.instruments.clone());
    let handlers = Handlers::build(&model)?;
    let index = model.aggregates.iter().map(|_| FastMap::default()).collect();
    let decided = model.decisions.iter().map(|_| FastMap::default()).collect();
    let positions = model.projections.iter().map(|_| FastMap::default()).collect();
    let state = RefCell::new(Inner {
        now,
        streams: Vec::new(),
        index,
        commits: Vec::new(),
        decided,
        rewrites: FastMap::default(),
        journal: Vec::new(),
        inputs: Vec::new(),
        views: KeyedMap::new(),
        folds: KeyedMap::new(),
        folded: FastMap::default(),
        emitted: KeyedMap::new(),
        vault: Vault::default(),
        entries: KeyedMap::new(),
        entry_meta: KeyedMap::new(),
        positions,
        held: Vec::new(),
        tasks: BTreeMap::new(),
        counter: 0,
        polling: Polling::default(),
        calls: VecDeque::new(),
        observed: Vec::new(),
        scheduled: Vec::new(),
        armed: FastMap::default(),
        sagas: BTreeMap::new(),
        signals: FastMap::default(),
        run_waiters: Vec::new(),
        interrupts: BTreeSet::new(),
        deaths: Vec::new(),
        failures: Vec::new(),
        violations: Vec::new(),
        seen: FastMap::default(),
        repeated: Vec::new(),
        fault: None,
    });
    let setup = Setup { model, wiring, handlers, telemetry, unit: Val::unit() };
    Ok(Runtime { run: Rc::new(Run { state, setup }), futures: RefCell::default() })
}

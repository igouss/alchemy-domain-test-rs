//! One run of a model: what it is given, its state, and the runtime that
//! owns it.

use crate::dynamic::Val;
use crate::host::BuildError;
use crate::model::ModelDef;
use crate::vault::Vault;
use std::cell::{Ref, RefCell, RefMut};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use super::{Handlers, Inner, LocalFut, Moment, Polling, RunTelemetry, Shared, Wiring};

/// What a run is given: none of it changes while it runs.
pub(crate) struct Setup {
    pub model: Rc<ModelDef>,
    pub wiring: Rc<Wiring>,
    /// The handlers, built from the model's factories.
    pub handlers: Handlers,
    /// What the run records its spans and metrics with.
    pub telemetry: Rc<RunTelemetry>,
    /// `()`, the state an aggregate's event carries to its consumers.
    pub unit: Val,
}

/// One run of a model, shared by what runs in it: its setup, and its state.
pub(crate) struct Run {
    state: RefCell<Inner>,
    pub setup: Setup,
}

impl Run {
    pub fn state(&self) -> Ref<'_, Inner> {
        self.state.borrow()
    }

    pub fn state_mut(&self) -> RefMut<'_, Inner> {
        self.state.borrow_mut()
    }

    /// The time on the run's clock.
    pub fn now(&self) -> Moment {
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

/// A fresh runtime for one run of the model, set up as `wiring` says: how
/// its calls are answered, the rules it holds each commit to, and what
/// records its telemetry.
///
/// # Errors
/// The fault of a factory of the model's handlers, or the model refused as
/// they were built.
pub(crate) fn new_runtime(
    model: Rc<ModelDef>,
    wiring: Rc<Wiring>,
    now: Moment,
) -> Result<Runtime, BuildError> {
    let telemetry = RunTelemetry::new(wiring.instruments.clone());
    let handlers = Handlers::build(&model)?;
    let index = model.aggregates.iter().map(|_| HashMap::new()).collect();
    let positions = model.projections.iter().map(|_| HashMap::new()).collect();
    let state = RefCell::new(Inner {
        now,
        streams: Vec::new(),
        index,
        commits: Vec::new(),
        decided: HashMap::new(),
        rewrites: HashMap::new(),
        journal: Vec::new(),
        inputs: Vec::new(),
        views: BTreeMap::new(),
        folded: HashMap::new(),
        emitted: BTreeMap::new(),
        vault: Vault::default(),
        entries: BTreeMap::new(),
        entry_meta: BTreeMap::new(),
        positions,
        tasks: BTreeMap::new(),
        counter: 0,
        polling: Polling::default(),
        calls: Vec::new(),
        observed: Vec::new(),
        scheduled: Vec::new(),
        armed: HashMap::new(),
        sagas: BTreeMap::new(),
        signals: HashMap::new(),
        run_waiters: Vec::new(),
        interrupts: BTreeSet::new(),
        deaths: Vec::new(),
        failures: Vec::new(),
        violations: Vec::new(),
        seen: HashMap::new(),
        fault: None,
    });
    let setup = Setup {
        model,
        wiring,
        handlers,
        telemetry,
        unit: Val::unit(),
    };
    Ok(Runtime {
        run: Rc::new(Run { state, setup }),
        futures: RefCell::default(),
    })
}

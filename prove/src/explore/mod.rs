//! The path explorer: runs a function again and again, once per feasible
//! path through its branches on symbolic values.
//!
//! A comparison of symbolic values returns a real `bool`. The explorer picks
//! the side, records the condition, and asks z3 whether the other side is
//! reachable too: when it is, the run's decisions so far plus the other side
//! are pushed as a prefix to run again. Shape choices (an enum's variant, an
//! `Option`'s presence, a `Vec`'s length, a `bool`) are decisions too, with
//! no condition. It is a depth-first search over decisions.
//!
//! The explorer lives in a thread local, so ordinary user code (operators,
//! `derive(PartialEq)`, iterators, closures) reaches it without a parameter.

mod decisions;
mod engine;
mod terms;

use alchemy_domain_test::symbolic::backend;
use alchemy_domain_test::verify::prover::Site;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::panic::{self, AssertUnwindSafe, Location};
use std::rc::Rc;
use std::sync::Once;
use z3::ast::{BV, Bool};
use z3::{Model, Params, SatResult, Solver};

use decisions::{branch, choose, note_bounded};
use engine::Engine;
pub(crate) use terms::Sort;
use terms::{Fresh, fresh_bv, fresh_str, term};

/// The width of an `Int`: exactly an `i64`.
pub(crate) const WIDTH: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Branch,
    Choice(usize),
}

#[derive(Clone, Copy, Debug)]
struct Step {
    kind: Kind,
    value: usize,
    at: &'static Location<'static>,
}

/// How far an exploration may go.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most paths to run before giving up with `Unknown`.
    pub max_paths: usize,
    /// The most decisions on one path: a loop over a symbolic bound never ends without it.
    pub max_depth: usize,
    /// The longest `Vec` a fresh value holds. A rule over one is at best `Bounded`.
    pub vec_bound: usize,
    /// The solver's time limit per question, in milliseconds.
    pub timeout_ms: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_paths: 2_000,
            max_depth: 200,
            vec_bound: 3,
            timeout_ms: 10_000,
        }
    }
}

/// Raised (as a panic payload) when symbolic code does something the
/// explorer cannot follow: it is reported, never guessed.
#[derive(Clone, Debug)]
pub struct Unsupported {
    pub what: String,
    /// The line of the domain's code that did it, when the value knows it:
    /// an operator's `#[track_caller]` caller. Formatting reaches a value
    /// through `core::fmt`, which passes on no caller.
    pub at: Option<Site>,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.at {
            Some(site) => write!(f, "{} at {site}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

/// Why a run stopped before its end, as a panic payload.
#[derive(Debug)]
enum Abort {
    /// The run took another decision than the prefix it replays: the code is not deterministic.
    Misread(String),
    TooDeep,
    /// Neither side of a branch is reachable: the path was infeasible all along.
    Infeasible,
    /// `assume` was false on this path: it is not one the proof is about.
    Pruned,
}

enum Mode {
    /// `Solver::clone` copies the solver: it is shared through an `Rc` instead.
    Symbolic { solver: Rc<Solver> },
    /// Builds concrete values from a model: the counterexample's inputs.
    Model {
        model: Model,
        choices: Vec<usize>,
        next: usize,
    },
}

struct Run {
    /// Which run this is: a symbolic value from another run is refused.
    id: u32,
    mode: Mode,
    /// The terms symbolic values stand for, one list per sort: an `Int`'s
    /// handle is its place in `bvs`, a `Str`'s its place in `strs`.
    bvs: Vec<BV>,
    strs: Vec<z3::ast::String>,
    /// The integer variables, to look for small values for a counterexample.
    ints: Vec<BV>,
    /// The variables made, by name and sort: a name is the value's path (`state.balance`).
    names: Vec<(String, Sort)>,
    used: HashSet<String>,
    /// The conditions this path took, in order.
    path: Vec<Bool>,
    prefix: Vec<Step>,
    taken: Vec<Step>,
    forks: Vec<Vec<Step>>,
    limits: Limits,
    bounded: bool,
    unknown: Option<String>,
}

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
    static RUNS: Cell<u32> = const { Cell::new(0) };
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Silence the panics of explored and replayed paths, on this thread only:
/// they are outcomes, not failures.
fn install_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET.with(Cell::get) {
                previous(info);
            }
        }));
    });
}

/// Run `f` with panics on this thread silenced, and catch its panic.
pub(crate) fn quietly<T>(f: impl FnOnce() -> T) -> Result<T, Box<dyn Any + Send>> {
    install_hook();
    let was = QUIET.with(|q| q.replace(true));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    QUIET.with(|q| q.set(was));
    result
}

#[track_caller]
fn with_run<R>(f: impl FnOnce(&mut Run) -> R) -> R {
    let at = Location::caller();
    RUN.with(|cell| {
        let mut run = cell.borrow_mut();
        let Some(run) = run.as_mut() else {
            drop(run);
            unsupported("a symbolic value was used outside a proof", Some(at))
        };
        f(run)
    })
}

pub(crate) fn unsupported(what: impl Into<String>, at: Option<&'static Location<'static>>) -> ! {
    panic::panic_any(Unsupported {
        what: what.into(),
        at: at.map(Site::of),
    })
}

fn trace(line: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("PROVE_TRACE").is_some()) {
        eprintln!("{}", line());
    }
}

/// How one path ended.
pub(crate) enum End<R> {
    Returned(R),
    /// It panicked: the message.
    Died(String),
    NotTranslated(Unsupported),
}

/// A path that ended: what a counterexample is read from.
pub(crate) struct Finished {
    solver: Rc<Solver>,
    /// The shape: the value each choice took.
    pub choices: Vec<usize>,
    ints: Vec<BV>,
    /// The conditions the path took.
    pub path: Vec<Bool>,
    /// The variables the path made, by name and sort.
    pub names: Vec<(String, Sort)>,
}

impl Finished {
    /// Values that take this path: small ones when there are, for a readable counterexample.
    pub(crate) fn model(&self) -> Result<Model, String> {
        self.model_in(&self.solver)
    }

    /// Values that take this path in `solver`, which holds its conditions and maybe more.
    pub(crate) fn model_in(&self, solver: &Solver) -> Result<Model, String> {
        for bound in [100, 10_000, 1 << 31] {
            let small: Vec<Bool> = self
                .ints
                .iter()
                .flat_map(|v| {
                    [
                        BV::from_i64(-bound, WIDTH).bvsle(v),
                        v.bvsle(BV::from_i64(bound, WIDTH)),
                    ]
                })
                .collect();
            if !small.is_empty()
                && solver.check_assumptions(&small) == SatResult::Sat
                && let Some(model) = solver.get_model()
            {
                return Ok(model);
            }
        }
        match solver.check() {
            SatResult::Sat => solver.get_model().ok_or_else(|| "no model".into()),
            SatResult::Unsat => Err("the path is unreachable".into()),
            SatResult::Unknown => Err(format!(
                "the solver could not find values for the path{}",
                solver
                    .get_reason_unknown()
                    .map_or_else(String::new, |r| format!(": {r}"))
            )),
        }
    }

    /// Build values from a model of this path: the same `fresh` code that
    /// built the symbolic inputs, now reading the model.
    pub(crate) fn build<T>(&self, model: Model, f: impl FnOnce() -> T) -> T {
        let run = Run {
            id: next_id(),
            mode: Mode::Model {
                model,
                choices: self.choices.clone(),
                next: 0,
            },
            bvs: Vec::new(),
            strs: Vec::new(),
            ints: Vec::new(),
            names: Vec::new(),
            used: HashSet::new(),
            path: Vec::new(),
            prefix: Vec::new(),
            taken: Vec::new(),
            forks: Vec::new(),
            limits: Limits::default(),
            bounded: false,
            unknown: None,
        };
        let _engine = backend::install(Rc::new(Engine));
        let previous = RUN.with(|cell| cell.replace(Some(run)));
        let built = quietly(f);
        RUN.with(|cell| cell.replace(previous));
        match built {
            Ok(built) => built,
            Err(payload) => panic::resume_unwind(payload),
        }
    }
}

fn next_id() -> u32 {
    RUNS.with(|runs| {
        runs.set(runs.get().wrapping_add(1));
        runs.get()
    })
}

/// What an exploration did besides the paths it showed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Summary {
    pub paths: usize,
    /// It stopped before the last path: too many paths, a path too deep, or the visitor asked.
    pub incomplete: Option<String>,
    pub bounded: bool,
    pub unknown: Option<String>,
    pub misread: Option<String>,
}

/// Run `body` once per feasible path; `visit` sees how each ended and says
/// whether to go on.
pub(crate) fn explore<R>(
    limits: Limits,
    body: impl Fn() -> R,
    mut visit: impl FnMut(End<R>, &Finished) -> bool,
) -> Summary {
    let mut summary = Summary::default();
    let mut stack: Vec<Vec<Step>> = vec![Vec::new()];
    let mut params = Params::new();
    params.set_u32("timeout", limits.timeout_ms);
    let _engine = backend::install(Rc::new(Engine));
    while let Some(prefix) = stack.pop() {
        if summary.paths >= limits.max_paths {
            summary.incomplete = Some(format!("there are more than {} paths", limits.max_paths));
            break;
        }
        summary.paths += 1;
        trace(|| format!("start path {}", summary.paths));
        let solver = Rc::new(Solver::new());
        solver
            .set_params(&params)
            .expect("the solver takes a timeout");
        let run = Run {
            id: next_id(),
            mode: Mode::Symbolic {
                solver: solver.clone(),
            },
            bvs: Vec::new(),
            strs: Vec::new(),
            ints: Vec::new(),
            names: Vec::new(),
            used: HashSet::new(),
            path: Vec::new(),
            prefix,
            taken: Vec::new(),
            forks: Vec::new(),
            limits,
            bounded: false,
            unknown: None,
        };
        RUN.with(|cell| *cell.borrow_mut() = Some(run));
        let result = quietly(&body);
        let run = RUN
            .with(|cell| cell.borrow_mut().take())
            .expect("the run is still there");
        trace(|| {
            let ended = result
                .as_ref()
                .map_or_else(|p| message(&**p), |_| "returned".into());
            format!(
                "path {}: {} decisions, {} forks, stack {}, {ended}",
                summary.paths,
                run.taken.len(),
                run.forks.len(),
                stack.len(),
            )
        });
        stack.extend(run.forks);
        summary.bounded |= run.bounded;
        if summary.unknown.is_none() {
            summary.unknown = run.unknown;
        }
        let Some(end) = ended(result, &mut summary, limits) else {
            continue;
        };
        let choices = run
            .taken
            .iter()
            .filter(|step| matches!(step.kind, Kind::Choice(_)))
            .map(|step| step.value)
            .collect();
        let finished = Finished {
            solver,
            choices,
            ints: run.ints,
            path: run.path,
            names: run.names,
        };
        if !visit(end, &finished) {
            if !stack.is_empty() {
                summary
                    .incomplete
                    .get_or_insert_with(|| "stopped at the first finding".into());
            }
            break;
        }
    }
    summary
}

/// How a path ended, for the visitor: none for a path that is not one the
/// proof is about (infeasible, pruned) or that the summary records (too
/// deep, misread).
fn ended<R>(
    result: Result<R, Box<dyn Any + Send>>,
    summary: &mut Summary,
    limits: Limits,
) -> Option<End<R>> {
    let payload = match result {
        Ok(value) => return Some(End::Returned(value)),
        Err(payload) => payload,
    };
    match payload.downcast::<Abort>() {
        Ok(abort) => {
            match *abort {
                Abort::Infeasible | Abort::Pruned => {}
                Abort::TooDeep => {
                    summary.incomplete = Some(format!(
                        "a path takes more than {} decisions (a loop over a symbolic bound?)",
                        limits.max_depth
                    ));
                }
                Abort::Misread(reason) => {
                    summary.misread.get_or_insert(reason);
                }
            }
            None
        }
        Err(payload) => Some(match payload.downcast::<Unsupported>() {
            Ok(unsupported) => End::NotTranslated(*unsupported),
            Err(payload) => End::Died(message(&*payload)),
        }),
    }
}

/// Whether a panic is the explorer's own signal (a decision replayed
/// wrongly, an assumption, a path too deep, an unsupported operation), which
/// user-level catching must let through.
pub(crate) fn is_control(payload: &(dyn Any + Send)) -> bool {
    payload.is::<Abort>() || payload.is::<Unsupported>()
}

/// A panic's message.
pub(crate) fn message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else if let Some(u) = payload.downcast_ref::<Unsupported>() {
        u.to_string()
    } else {
        "a panic with a payload that is not a string".into()
    }
}

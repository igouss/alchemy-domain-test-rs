//! The seam between the values and a prover: what a prover implements to
//! give `Int` and `Str` their symbolic side. Domain code never uses it.
//!
//! It keeps this crate free of a solver: `alchemy-domain-prove` implements
//! [`Backend`] with z3, and installs it on its thread for the time it runs
//! domain code. Concrete values never reach it: only a fresh value, a choice, and an
//! operation with a symbolic operand do. Without one installed, a symbolic
//! value cannot exist, and `fresh` and `choose` panic.

use super::{Int, Str};
use std::cell::RefCell;
use std::panic::Location;
use std::rc::Rc;

/// A symbolic value: the term it stands for, in the run of the prover that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    /// The term's place among the terms its run made.
    pub index: u32,
    /// The prover run that made it: a term is read only in its own run.
    pub run: u32,
}

/// A value as a backend reads an operand: known, or the term it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known<T> {
    /// A value known as it is: no term stands for it.
    Concrete(T),
    /// A symbolic value: the term it stands for.
    Symbolic(Handle),
}

/// An arithmetic operation of [`Int`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arith {
    /// `a + b`.
    Add,
    /// `a - b`.
    Sub,
    /// `a * b`.
    Mul,
    /// `a / b`, rounded toward zero as `i64` divides.
    Div,
    /// `a % b`, with the sign of `a` as `i64`'s remainder has.
    Rem,
}

/// A comparison of [`Int`]s: the others are these with the operands swapped or negated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compare {
    /// `a == b`.
    Eq,
    /// `a < b`.
    Lt,
    /// `a <= b`.
    Le,
}

/// What a prover does where a symbolic value is involved. A method that
/// cannot go on (a path left out, an operation it does not follow) panics
/// with a payload of its own, which the prover catches.
pub trait Backend {
    /// A fresh symbolic [`Int`], standing for any value, named `name` in what the prover reports.
    fn fresh_int(&self, name: &str) -> Int;
    /// A fresh symbolic [`Str`], standing for any string, named `name` in what the prover reports.
    fn fresh_str(&self, name: &str) -> Str;
    /// One of `among` shapes, each explored.
    fn choose(&self, among: usize, at: &'static Location<'static>) -> usize;
    /// The longest `Vec` a fresh value holds; it notes that a value was cut short.
    fn vec_bound(&self) -> usize;
    /// Leave this path out: an assumption is false on it.
    fn prune(&self) -> !;
    /// `a op b`, with at least one symbolic operand. Panics with a concrete
    /// [`Int`]'s message on the side where it overflows or divides by zero.
    fn arith(&self, op: Arith, a: Int, b: Int, at: &'static Location<'static>) -> Int;
    /// `-a`, with `a` symbolic. Panics with a concrete [`Int`]'s message on the side where
    /// it overflows.
    fn neg(&self, a: Int, at: &'static Location<'static>) -> Int;
    /// Which side of the comparison this path takes.
    fn compare(&self, cmp: Compare, a: Int, b: Int, at: &'static Location<'static>) -> bool;
    /// Which side of `a == b` this path takes, with at least one symbolic operand.
    fn str_eq(&self, a: &Str, b: &Str, at: &'static Location<'static>) -> bool;
    /// Something done to a symbolic value that the prover does not follow:
    /// at the line of the domain's code that did it, when the value knows it.
    fn unsupported(&self, what: &str, at: Option<&'static Location<'static>>) -> !;
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<dyn Backend>>> = const { RefCell::new(None) };
}

/// The backend installed on this thread, if a proof is running.
#[must_use]
pub fn current() -> Option<Rc<dyn Backend>> {
    CURRENT.with(|current| current.borrow().clone())
}

/// Install a backend on this thread until the guard is dropped.
#[must_use = "the backend is uninstalled when the guard is dropped"]
pub fn install(backend: Rc<dyn Backend>) -> Installed {
    let previous = CURRENT.with(|current| current.replace(Some(backend)));
    Installed { previous }
}

/// Puts back the backend that was installed before.
pub struct Installed {
    previous: Option<Rc<dyn Backend>>,
}

impl std::fmt::Debug for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installed").finish_non_exhaustive()
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT.with(|current| *current.borrow_mut() = previous);
    }
}

/// Whether a prover runs on this thread.
pub(super) fn proving() -> bool {
    CURRENT.with(|current| current.borrow().is_some())
}

/// Something done to a symbolic value that is not followed, at the domain's
/// line that did it when the caller knows it.
pub(crate) fn unsupported(what: &str, at: Option<&'static Location<'static>>) -> ! {
    match current() {
        Some(backend) => backend.unsupported(what, at),
        None => panic!("{what}, outside a proof (a symbolic value kept from one?)"),
    }
}

/// The backend, for an operation with a symbolic operand.
#[track_caller]
pub(super) fn needed() -> Rc<dyn Backend> {
    current()
        .unwrap_or_else(|| panic!("a symbolic value was used outside a proof (kept from one?)"))
}

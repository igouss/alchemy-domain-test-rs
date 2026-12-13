//! Values a proof can reason about: [`Int`] and [`Str`] (and
//! [`Timestamp`](crate::time::Timestamp), which holds an `Int`), and the
//! [`Symbolic`] trait that makes a fresh, unknown value of a type.
//!
//! Domain code is ordinary Rust over `Int` and `Str` instead of `i64` and
//! `String`. In a story, a test or production they hold concrete values and
//! never leave this crate: no dependency, no solver. A prover (the
//! `prove` feature's) installs a backend on its
//! thread while it runs the real `decide`, `evolve` and rule code: a value
//! built by [`Symbolic::fresh`] then stands for a solver term, and each
//! comparison of one is a branch the prover takes both ways.

pub(crate) mod backend;
mod int;
mod str;

pub use int::Int;
pub use str::Str;

/// `#[derive(Symbolic)]`: each field fresh, each variant explored. Feature
/// `derive` (on by default).
///
/// A field takes `#[symbolic(range = ..)]`, kept in that range, or
/// `#[symbolic(default)]`, always its `Default` (a field a proof does not
/// vary); `allowed` checks both:
///
/// ```
/// use alchemy_domain_test::prelude::*;
///
/// #[derive(Symbolic)]
/// struct Turn {
///     id: Str,
///     #[symbolic(range = 1..=5)]
///     level: Int,
///     #[symbolic(default)]
///     note: String,
/// }
///
/// let turn = |level: i64, note: &str| Turn { id: "t-1".into(), level: level.into(), note: note.into() };
/// assert!(turn(5, "").allowed());
/// assert!(!turn(6, "").allowed());
/// assert!(!turn(5, "seen").allowed());
/// ```
///
/// A union has no fields to make fresh:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// union Bits {
///     whole: u64,
///     halves: (u32, u32),
/// }
/// ```
///
/// `range` and `default` are the attribute's only keys:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// struct Turn {
///     #[symbolic(min = 1)]
///     level: Int,
/// }
/// ```
///
/// a range is written as one:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// struct Turn {
///     #[symbolic(range = 5)]
///     level: Int,
/// }
/// ```
///
/// `default` takes no value:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// struct Turn {
///     #[symbolic(default = 0)]
///     level: Int,
/// }
/// ```
///
/// a field is kept in a range or at its default, not both:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// struct Turn {
///     #[symbolic(range = 1..=5, default)]
///     level: Int,
/// }
/// ```
///
/// and the attribute keeps a field, not a variant:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// enum Turn {
///     #[symbolic(default)]
///     Skipped,
///     Played(Int),
/// }
/// ```
///
/// nor a type:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Symbolic)]
/// #[symbolic(default)]
/// struct Turn {
///     level: Int,
/// }
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Symbolic;

use crate::message::Redacted;
use std::panic::Location;

/// A type a proof can make a fresh, unknown value of: the state, command and
/// request contexts of a proof.
///
/// Leaves ([`Int`], [`Str`], [`Timestamp`](crate::time::Timestamp)) become
/// symbols. Shapes (an enum's variant, an `Option`'s presence, a `Vec`'s
/// length, a `bool`) are picked with [`choose`]: each one is explored as a path of its own, so a `match` in
/// domain code runs on a real Rust value. The same `fresh` builds a
/// counterexample's concrete values from the solver's model.
///
/// Derive it (`#[derive(Symbolic)]`, feature `derive`), or implement it by
/// hand. A narrow integer is an `Int` kept in its range:
/// `#[symbolic(range = 0..=255)] risk: Int`, or [`assume`] in a hand impl,
/// which [`allowed`](Symbolic::allowed) then checks.
pub trait Symbolic: Sized {
    /// A fresh value; `name` names its symbols (`state.balance`).
    ///
    /// # Panics
    /// Outside a proof, for a value that needs one to be made (an `Int`, a
    /// `Str`, a `Vec`, a choice of shape): only a prover makes fresh values.
    fn fresh(name: &str) -> Self;

    /// Whether the value is one `fresh` makes: everything `fresh` assumes
    /// holds of it. A proof starts each command from a fresh state, so it
    /// follows from the one before only where every command leaves a state
    /// this allows: the prover checks it of each state a command leaves.
    fn allowed(&self) -> bool;
}

/// Pick one of `among` shapes: an enum's variant, an `Option`'s presence, a
/// `Vec`'s length. A proof explores every one.
///
/// # Panics
/// Outside a proof: there is nothing to pick from.
#[track_caller]
#[must_use]
pub fn choose(among: usize) -> usize {
    let at = Location::caller();
    match backend::current() {
        Some(backend) => backend.choose(among, at),
        None => panic!("choose is for building values in a proof: none is running"),
    }
}

/// Only values where `cond` holds are ones the proof is about: in a proof,
/// a path where it is false is left out, not reported. Outside one it checks.
///
/// # Panics
/// Outside a proof, when `cond` is false.
#[track_caller]
pub fn assume(cond: bool) {
    if !cond {
        left_out();
    }
}

/// A path where an assumption does not hold: left out of a proof, a panic outside one.
#[track_caller]
fn left_out() -> ! {
    match backend::current() {
        Some(backend) => backend.prune(),
        None => panic!("an assumed condition does not hold"),
    }
}

impl Symbolic for Int {
    fn fresh(name: &str) -> Self {
        match backend::current() {
            Some(backend) => Int::from_known(backend.fresh_int(name)),
            None => panic!("Int::fresh is for proofs: none is running"),
        }
    }
    fn allowed(&self) -> bool {
        true
    }
}

impl Symbolic for Str {
    fn fresh(name: &str) -> Self {
        match backend::current() {
            Some(backend) => Str::from_known(backend.fresh_str(name)),
            None => panic!("Str::fresh is for proofs: none is running"),
        }
    }
    fn allowed(&self) -> bool {
        true
    }
}

/// Both values, each explored: no symbol, nothing lost.
impl Symbolic for bool {
    #[track_caller]
    fn fresh(_: &str) -> Self {
        choose(2) == 1
    }
    fn allowed(&self) -> bool {
        true
    }
}

impl Symbolic for () {
    fn fresh(_: &str) -> Self {}
    fn allowed(&self) -> bool {
        true
    }
}

impl<T: Symbolic> Symbolic for Option<T> {
    #[track_caller]
    fn fresh(name: &str) -> Self {
        (choose(2) == 1).then(|| T::fresh(name))
    }
    fn allowed(&self) -> bool {
        self.as_ref().is_none_or(T::allowed)
    }
}

impl<T: Symbolic> Symbolic for Box<T> {
    fn fresh(name: &str) -> Self {
        Box::new(T::fresh(name))
    }
    fn allowed(&self) -> bool {
        T::allowed(self)
    }
}

/// A redacted value is as fresh as the value it hides.
impl<T: Symbolic> Symbolic for Redacted<T> {
    fn fresh(name: &str) -> Self {
        Redacted::new(T::fresh(name))
    }
    fn allowed(&self) -> bool {
        self.value().allowed()
    }
}

/// Every length up to the proof's bound: a verdict over one is at best `Bounded`.
impl<T: Symbolic> Symbolic for Vec<T> {
    #[track_caller]
    fn fresh(name: &str) -> Self {
        let bound = match backend::current() {
            Some(backend) => backend.vec_bound(),
            None => panic!("Vec::fresh is for proofs: none is running"),
        };
        let len = choose(bound + 1);
        (0..len).map(|i| T::fresh(&format!("{name}[{i}]"))).collect()
    }
    /// Each item allowed. A longer list than the proof's bound is allowed:
    /// the bound is what a verdict of `Bounded` says it is.
    fn allowed(&self) -> bool {
        self.iter().all(T::allowed)
    }
}

impl<A: Symbolic, B: Symbolic> Symbolic for (A, B) {
    fn fresh(name: &str) -> Self {
        (A::fresh(&format!("{name}.0")), B::fresh(&format!("{name}.1")))
    }
    fn allowed(&self) -> bool {
        self.0.allowed() && self.1.allowed()
    }
}

impl<A: Symbolic, B: Symbolic, C: Symbolic> Symbolic for (A, B, C) {
    fn fresh(name: &str) -> Self {
        (
            A::fresh(&format!("{name}.0")),
            B::fresh(&format!("{name}.1")),
            C::fresh(&format!("{name}.2")),
        )
    }
    fn allowed(&self) -> bool {
        self.0.allowed() && self.1.allowed() && self.2.allowed()
    }
}

/// An uninhabited type has no value: a path that needs one is left out.
impl Symbolic for std::convert::Infallible {
    fn fresh(_: &str) -> Self {
        left_out()
    }
    fn allowed(&self) -> bool {
        match *self {}
    }
}

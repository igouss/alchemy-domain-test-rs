//! The terms symbolic values stand for: each run's terms by sort, and the
//! fresh variables a proof's inputs are made of.

use alchemy_domain_test::symbolic::backend::Handle;
use std::panic::Location;
use z3::ast::BV;

use super::{Mode, Run, WIDTH, unsupported, with_run};

/// The sort of a variable: an `Int`'s bit-vector, or a `Str`'s string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Bv,
    Str,
}

impl Sort {
    pub(crate) fn smt(self) -> &'static str {
        match self {
            Sort::Bv => "(_ BitVec 64)",
            Sort::Str => "String",
        }
    }
    pub(crate) fn word(self) -> &'static str {
        match self {
            Sort::Bv => "int",
            Sort::Str => "str",
        }
    }
    pub(crate) fn from_word(word: &str) -> Option<Sort> {
        match word {
            "int" => Some(Sort::Bv),
            "str" => Some(Sort::Str),
            _ => None,
        }
    }
}

/// The term a symbolic value stands for: its place among the run's terms
/// of its sort (`Run::bvs` or `Run::strs`).
pub(super) fn term<T: Clone>(
    handle: Handle,
    at: &'static Location<'static>,
    sort: impl FnOnce(&Run) -> &[T],
) -> T {
    let found =
        with_run(|run| (run.id == handle.run).then(|| sort(run)[handle.index as usize].clone()));
    match found {
        Some(value) => value,
        None => unsupported(
            "a symbolic value kept from another path (in a static?)",
            Some(at),
        ),
    }
}

/// Keep a bit-vector, for an `Int` to stand for.
pub(super) fn push_bv(bv: BV) -> Handle {
    with_run(|run| run.push_bv(bv))
}

impl Run {
    pub(super) fn push_bv(&mut self, bv: BV) -> Handle {
        self.bvs.push(bv);
        self.handle(self.bvs.len() - 1)
    }

    fn push_str(&mut self, s: z3::ast::String) -> Handle {
        self.strs.push(s);
        self.handle(self.strs.len() - 1)
    }

    /// The handle of a term at `index` among this run's of its sort.
    fn handle(&self, index: usize) -> Handle {
        Handle {
            // A run holding 2^32 terms of a sort would hold hundreds of
            // gigabytes of z3 terms first: the limits end a path long before.
            index: u32::try_from(index).expect("fewer than 2^32 terms of a sort"),
            run: self.id,
        }
    }
}

/// The value of a fresh variable: a new 64-bit constant, or, while a
/// counterexample is built, the model's value of it.
pub(crate) enum Fresh<S, C> {
    Symbolic(S),
    Concrete(C),
}

impl Run {
    /// A variable's name: the value's path, made unique within the run.
    fn name(&mut self, name: &str, sort: Sort) -> String {
        let mut unique = name.to_string();
        let mut n = 1;
        while !self.used.insert(unique.clone()) {
            n += 1;
            unique = format!("{name}#{n}");
        }
        self.names.push((unique.clone(), sort));
        unique
    }
}

pub(super) fn fresh_bv(name: &str) -> Fresh<Handle, i64> {
    with_run(|run| {
        let name = run.name(name, Sort::Bv);
        let bv = BV::new_const(name, WIDTH);
        match &run.mode {
            Mode::Symbolic { .. } => {
                run.ints.push(bv.clone());
                Fresh::Symbolic(run.push_bv(bv))
            }
            Mode::Model { model, .. } => {
                let value = model
                    .eval(&bv, true)
                    .and_then(|v| v.as_u64())
                    .expect("the model gives every variable a value");
                Fresh::Concrete(value.cast_signed())
            }
        }
    })
}

pub(super) fn fresh_str(name: &str) -> Fresh<Handle, String> {
    with_run(|run| {
        let name = run.name(name, Sort::Str);
        let s = z3::ast::String::new_const(name);
        match &run.mode {
            Mode::Symbolic { .. } => Fresh::Symbolic(run.push_str(s)),
            Mode::Model { model, .. } => Fresh::Concrete(
                model
                    .eval(&s, true)
                    .and_then(|v| v.as_string())
                    .expect("the model gives every variable a value"),
            ),
        }
    })
}

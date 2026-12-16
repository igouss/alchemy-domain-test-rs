//! The terms symbolic values stand for: each run's terms by sort, and the
//! fresh variables a proof's inputs are made of.

use crate::symbolic::backend::{Handle, Known};
use std::panic::Location;
use std::rc::Rc;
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

pub(super) fn term<T: Clone>(
    handle: Handle,
    at: &'static Location<'static>,
    sort: impl FnOnce(&Run) -> &[T],
) -> T {
    let found =
        with_run(|run| (run.id == handle.run).then(|| sort(run)[handle.index as usize].clone()));
    match found {
        Some(value) => value,
        None => unsupported("a symbolic value kept from another path (in a static?)", Some(at)),
    }
}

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

    fn handle(&self, index: usize) -> Handle {
        let Ok(index) = u32::try_from(index) else {
            unsupported("a path with 2^32 terms of one sort", None)
        };
        Handle { index, run: self.id }
    }
}

impl Run {
    fn name(&mut self, name: &str, sort: Sort) -> Rc<str> {
        let mut unique: Rc<str> = name.into();
        let mut n = 1;
        while !self.used.insert(unique.clone()) {
            n += 1;
            unique = format!("{name}#{n}").into();
        }
        self.names.push((unique.clone(), sort));
        unique
    }
}

pub(super) fn fresh_bv(name: &str) -> Known<i64> {
    with_run(|run| {
        let name = run.name(name, Sort::Bv);
        let bv = BV::new_const(&*name, WIDTH);
        match &run.mode {
            Mode::Symbolic { .. } => {
                run.ints.push(bv.clone());
                Known::Symbolic(run.push_bv(bv))
            }
            Mode::Model { model, .. } => {
                let Some(value) = model.eval(&bv, true).and_then(|v| v.as_u64()) else {
                    unsupported(format!("the solver's model gave {bv} no value"), None)
                };
                Known::Concrete(value.cast_signed())
            }
        }
    })
}

pub(super) fn fresh_str(name: &str) -> Known<String> {
    with_run(|run| {
        let name = run.name(name, Sort::Str);
        let s = z3::ast::String::new_const(&*name);
        match &run.mode {
            Mode::Symbolic { .. } => Known::Symbolic(run.push_str(s)),
            Mode::Model { model, .. } => match model.eval(&s, true).and_then(|v| v.as_string()) {
                Some(value) => Known::Concrete(value),
                None => unsupported(format!("the solver's model gave {s} no value"), None),
            },
        }
    })
}

//! The backend symbolic values call while a proof runs: z3 terms for an
//! `Int`'s arithmetic and comparisons, a `Str`'s equality.

use crate::symbolic::backend::{Arith, Backend, Compare, Handle, Known};
use std::panic::Location;
use z3::ast::{BV, Bool};

use super::terms::push_bv;
use super::{
    WIDTH, branch, choose, fresh_bv, fresh_str, left_out, note_bounded, term, unsupported,
};

/// The values' backend while a proof runs on this thread: every symbolic
/// operation lands here, and is answered from the running `Run`.
pub(super) struct Engine;

/// The term of an `Int`: a constant, or the one its handle names.
fn bv(value: Known<i64>, at: &'static Location<'static>) -> BV {
    match value {
        Known::Concrete(value) => BV::from_i64(value, WIDTH),
        Known::Symbolic(handle) => term(handle, at, |run| &run.bvs),
    }
}

fn string(value: Known<&str>, at: &'static Location<'static>) -> z3::ast::String {
    match value {
        Known::Concrete(text) => text
            .parse::<z3::ast::String>()
            .unwrap_or_else(|_| unsupported("a string with a NUL in it", Some(at))),
        Known::Symbolic(handle) => term(handle, at, |run| &run.strs),
    }
}

/// Dies on this path when `cond` can hold here: the explorer runs the other side too.
fn guard(cond: &Bool, message: &'static str, at: &'static Location<'static>) {
    assert!(!branch(cond, at), "{message}");
}

impl Backend for Engine {
    fn fresh_int(&self, name: &str) -> Known<i64> {
        fresh_bv(name)
    }

    fn fresh_str(&self, name: &str) -> Known<String> {
        fresh_str(name)
    }

    fn choose(&self, among: usize, at: &'static Location<'static>) -> usize {
        choose(among, at)
    }

    fn vec_bound(&self) -> usize {
        note_bounded()
    }

    fn prune(&self) -> ! {
        left_out()
    }

    fn arith(
        &self,
        op: Arith,
        a: Known<i64>,
        b: Known<i64>,
        at: &'static Location<'static>,
    ) -> Handle {
        let (x, y) = (bv(a, at), bv(b, at));
        let zero = BV::from_i64(0, WIDTH);
        match op {
            Arith::Add => guard(
                &Bool::or(&[x.bvadd_no_overflow(&y, true).not(), x.bvadd_no_underflow(&y).not()]),
                "Int addition overflowed",
                at,
            ),
            Arith::Sub => guard(
                &Bool::or(&[x.bvsub_no_overflow(&y).not(), x.bvsub_no_underflow(&y, true).not()]),
                "Int subtraction overflowed",
                at,
            ),
            Arith::Mul => guard(
                &Bool::or(&[x.bvmul_no_overflow(&y, true).not(), x.bvmul_no_underflow(&y).not()]),
                "Int multiplication overflowed",
                at,
            ),
            Arith::Div => {
                guard(&y.eq(&zero), "Int division by zero", at);
                guard(&x.bvsdiv_no_overflow(&y).not(), "Int division overflowed", at);
            }
            Arith::Rem => {
                guard(&y.eq(&zero), "Int remainder by zero", at);
                guard(
                    &Bool::and(&[
                        x.eq(BV::from_i64(i64::MIN, WIDTH)),
                        y.eq(BV::from_i64(-1, WIDTH)),
                    ]),
                    "Int remainder overflowed",
                    at,
                );
            }
        }
        let result = match op {
            Arith::Add => x.bvadd(&y),
            Arith::Sub => x.bvsub(&y),
            Arith::Mul => x.bvmul(&y),
            Arith::Div => x.bvsdiv(&y),
            Arith::Rem => x.bvsrem(&y),
        };
        push_bv(result)
    }

    fn neg(&self, a: Handle, at: &'static Location<'static>) -> Handle {
        let x = bv(Known::Symbolic(a), at);
        guard(&x.bvneg_no_overflow().not(), "Int negation overflowed", at);
        push_bv(x.bvneg())
    }

    fn compare(
        &self,
        cmp: Compare,
        a: Known<i64>,
        b: Known<i64>,
        at: &'static Location<'static>,
    ) -> bool {
        let (x, y) = (bv(a, at), bv(b, at));
        let cond = match cmp {
            Compare::Eq => x.eq(&y),
            Compare::Lt => x.bvslt(&y),
            Compare::Le => x.bvsle(&y),
        };
        branch(&cond, at)
    }

    fn str_eq(&self, a: Known<&str>, b: Known<&str>, at: &'static Location<'static>) -> bool {
        branch(&string(a, at).eq(string(b, at)), at)
    }

    fn unsupported(&self, what: &str, at: Option<&'static Location<'static>>) -> ! {
        unsupported(what, at)
    }
}

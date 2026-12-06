//! The backend symbolic values call while a proof runs: z3 terms for an
//! `Int`'s arithmetic and comparisons, a `Str`'s equality.

use alchemy_domain_test::symbolic::backend::{Arith, Backend, Compare, Known};
use alchemy_domain_test::symbolic::{Int, Str};
use std::panic::{self, Location};
use z3::ast::{BV, Bool};

use super::terms::push_bv;
use super::{
    Abort, Fresh, WIDTH, branch, choose, fresh_bv, fresh_str, note_bounded, term, unsupported,
};

/// The values' backend while a proof runs on this thread: every symbolic
/// operation lands here, and is answered from the running `Run`.
pub(super) struct Engine;

/// The term of an `Int`: a constant, or the one its handle names.
fn bv(value: Int, at: &'static Location<'static>) -> BV {
    match value.known() {
        Known::Concrete(value) => BV::from_i64(value, WIDTH),
        Known::Symbolic(handle) => term(handle, at, |run| &run.bvs),
    }
}

fn string(value: &Str, at: &'static Location<'static>) -> z3::ast::String {
    match value.known() {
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
    fn fresh_int(&self, name: &str) -> Int {
        match fresh_bv(name) {
            Fresh::Symbolic(handle) => Int::from_handle(handle),
            Fresh::Concrete(value) => Int::new(value),
        }
    }

    fn fresh_str(&self, name: &str) -> Str {
        match fresh_str(name) {
            Fresh::Symbolic(handle) => Str::from_handle(handle),
            Fresh::Concrete(value) => Str::from(value),
        }
    }

    fn choose(&self, among: usize, at: &'static Location<'static>) -> usize {
        choose(among, at)
    }

    fn vec_bound(&self) -> usize {
        note_bounded()
    }

    fn prune(&self) -> ! {
        panic::panic_any(Abort::Pruned)
    }

    fn arith(&self, op: Arith, a: Int, b: Int, at: &'static Location<'static>) -> Int {
        let (x, y) = (bv(a, at), bv(b, at));
        let zero = BV::from_i64(0, WIDTH);
        match op {
            Arith::Add => guard(
                &Bool::or(&[
                    x.bvadd_no_overflow(&y, true).not(),
                    x.bvadd_no_underflow(&y).not(),
                ]),
                "attempt to add with overflow",
                at,
            ),
            Arith::Sub => guard(
                &Bool::or(&[
                    x.bvsub_no_overflow(&y).not(),
                    x.bvsub_no_underflow(&y, true).not(),
                ]),
                "attempt to subtract with overflow",
                at,
            ),
            Arith::Mul => guard(
                &Bool::or(&[
                    x.bvmul_no_overflow(&y, true).not(),
                    x.bvmul_no_underflow(&y).not(),
                ]),
                "attempt to multiply with overflow",
                at,
            ),
            Arith::Div => {
                guard(&y.eq(&zero), "attempt to divide by zero", at);
                guard(
                    &x.bvsdiv_no_overflow(&y).not(),
                    "attempt to divide with overflow",
                    at,
                );
            }
            Arith::Rem => {
                guard(
                    &y.eq(&zero),
                    "attempt to calculate the remainder with a divisor of zero",
                    at,
                );
                guard(
                    &Bool::and(&[
                        x.eq(BV::from_i64(i64::MIN, WIDTH)),
                        y.eq(BV::from_i64(-1, WIDTH)),
                    ]),
                    "attempt to calculate the remainder with overflow",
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
        Int::from_handle(push_bv(result))
    }

    fn neg(&self, a: Int, at: &'static Location<'static>) -> Int {
        let x = bv(a, at);
        guard(
            &x.bvneg_no_overflow().not(),
            "attempt to negate with overflow",
            at,
        );
        Int::from_handle(push_bv(x.bvneg()))
    }

    fn compare(&self, cmp: Compare, a: Int, b: Int, at: &'static Location<'static>) -> bool {
        let (x, y) = (bv(a, at), bv(b, at));
        let cond = match cmp {
            Compare::Eq => x.eq(&y),
            Compare::Lt => x.bvslt(&y),
            Compare::Le => x.bvsle(&y),
        };
        branch(&cond, at)
    }

    fn str_eq(&self, a: &Str, b: &Str, at: &'static Location<'static>) -> bool {
        branch(&string(a, at).eq(string(b, at)), at)
    }

    fn unsupported(&self, what: &str, at: Option<&'static Location<'static>>) -> ! {
        unsupported(what, at)
    }
}

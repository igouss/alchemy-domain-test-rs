//! The decisions a path takes: a shape chosen, or a side of a symbolic
//! condition, replayed from the prefix it runs again or forked for the
//! other side.

use std::panic::{self, Location};
use z3::ast::Bool;
use z3::{SatResult, Solver};

use super::{Abort, Kind, Mode, Run, Step, trace, with_run};

/// Pick one of `n` shapes: an enum's variant, an `Option`'s presence, a
/// `Vec`'s length. Every one is explored.
pub(super) fn choose(n: usize, at: &'static Location<'static>) -> usize {
    let picked = with_run(|run| run.choose(n, at));
    match picked {
        Ok(value) => value,
        Err(abort) => panic::panic_any(abort),
    }
}

/// Note that a fresh value was cut short: the verdict is at best `Bounded`.
pub(super) fn note_bounded() -> usize {
    with_run(|run| {
        run.bounded = true;
        run.limits.vec_bound
    })
}

/// Which side of a symbolic condition this path takes.
pub(super) fn branch(cond: &Bool, at: &'static Location<'static>) -> bool {
    let taken = with_run(|run| run.branch(cond, at));
    match taken {
        Ok(side) => side,
        Err(abort) => panic::panic_any(abort),
    }
}

fn ask(solver: &Solver, cond: &Bool) -> SatResult {
    let t = std::time::Instant::now();
    let answer = solver.check_assumptions(std::slice::from_ref(cond));
    trace(|| format!("  ask {cond} -> {answer:?} in {:?}", t.elapsed()));
    answer
}

impl Run {
    fn replay(
        &mut self,
        kind: Kind,
        at: &'static Location<'static>,
    ) -> Result<Option<usize>, Abort> {
        let i = self.taken.len();
        if i >= self.limits.max_depth {
            return Err(Abort::TooDeep);
        }
        let Some(step) = self.prefix.get(i).copied() else {
            return Ok(None);
        };
        if step.kind != kind || step.at != at {
            return Err(Abort::Misread(format!(
                "decision {} was {:?} at {}:{} the first time, and {:?} at {}:{} when run again",
                i + 1,
                step.kind,
                step.at.file(),
                step.at.line(),
                kind,
                at.file(),
                at.line()
            )));
        }
        self.taken.push(step);
        Ok(Some(step.value))
    }

    fn choose(&mut self, n: usize, at: &'static Location<'static>) -> Result<usize, Abort> {
        if let Mode::Model { choices, next, .. } = &mut self.mode {
            let value = choices[*next];
            *next += 1;
            return Ok(value);
        }
        trace(|| format!("  choose {n} at {}:{}", at.file(), at.line()));
        if let Some(value) = self.replay(Kind::Choice(n), at)? {
            return Ok(value);
        }
        for other in (1..n).rev() {
            let mut fork = self.taken.clone();
            fork.push(Step {
                kind: Kind::Choice(n),
                value: other,
                at,
            });
            self.forks.push(fork);
        }
        self.taken.push(Step {
            kind: Kind::Choice(n),
            value: 0,
            at,
        });
        Ok(0)
    }

    fn branch(&mut self, cond: &Bool, at: &'static Location<'static>) -> Result<bool, Abort> {
        let Mode::Symbolic { solver } = &self.mode else {
            return Err(Abort::Misread(
                "a symbolic condition was met while a counterexample was built".into(),
            ));
        };
        let solver = solver.clone();
        trace(|| {
            format!(
                "  branch at {}:{} (decision {})",
                at.file(),
                at.line(),
                self.taken.len() + 1
            )
        });
        if let Some(value) = self.replay(Kind::Branch, at)? {
            let side = value == 1;
            let taken = if side { cond.clone() } else { cond.not() };
            solver.assert(&taken);
            self.path.push(taken);
            return Ok(side);
        }
        let yes = ask(&solver, cond);
        let no = ask(&solver, &cond.not());
        for answer in [yes, no] {
            if answer == SatResult::Unknown && self.unknown.is_none() {
                self.unknown = Some(format!(
                    "the solver could not decide a branch at {}:{}{}",
                    at.file(),
                    at.line(),
                    solver
                        .get_reason_unknown()
                        .map_or_else(String::new, |r| format!(": {r}"))
                ));
            }
        }
        let side = match (yes != SatResult::Unsat, no != SatResult::Unsat) {
            (true, true) => {
                let mut fork = self.taken.clone();
                fork.push(Step {
                    kind: Kind::Branch,
                    value: 0,
                    at,
                });
                self.forks.push(fork);
                true
            }
            (true, false) => true,
            (false, true) => false,
            (false, false) => return Err(Abort::Infeasible),
        };
        self.taken.push(Step {
            kind: Kind::Branch,
            value: usize::from(side),
            at,
        });
        let taken = if side { cond.clone() } else { cond.not() };
        solver.assert(&taken);
        self.path.push(taken);
        Ok(side)
    }
}

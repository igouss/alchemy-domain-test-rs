use crate::runtime::{Access, Accesses, Ready, Scheduler, Unit};

/// What picks each step of a sequence: its command, the answer each call
/// is given, and, as its scheduler, the order of what is ready.
pub(in crate::verify) trait Picker: Scheduler {
    fn pick(&mut self, among: usize) -> usize;

    /// A command was sent, or the clock moved: what it sets off is a move of its own.
    fn next_move(&mut self) {}

    /// Whether the run so far ran a unit behind one that was ready before it.
    fn out_of_order(&self) -> bool;
}

/// Every pick in turn, depth first: each run replays the picks before the
/// last one that has more to try. What is ready runs in order; with
/// `reorder`, a unit that ran first and conflicts with one that waited
/// beside it is also run behind every unit that waited beside it, once a move.
#[derive(Default)]
pub(super) struct Exhaustive {
    path: Vec<(usize, usize)>,
    depth: usize,
    pub(super) reorder: bool,
    run: Reordered,
}

/// How far a run reordered what was ready.
#[derive(Default)]
struct Reordered {
    accessed: Accesses,
    /// Each choice a unit ran first at, by its place in the path, and the units that waited beside it.
    firsts: Vec<(usize, Unit, Vec<Unit>)>,
    /// The unit run behind the others, and those it waits behind while any of them is ready.
    behind: Option<(Unit, Vec<Unit>)>,
    /// Whether this move ran a unit behind the others.
    spent: bool,
    /// Whether the run ran a unit behind one that was ready before it.
    out_of_order: bool,
}

impl Exhaustive {
    pub(super) fn new(reorder: bool) -> Exhaustive {
        Exhaustive { reorder, ..Exhaustive::default() }
    }

    /// The picks given, then the first of each.
    pub(super) fn replaying(picks: &[usize]) -> Exhaustive {
        Exhaustive {
            path: picks.iter().map(|&pick| (pick + 1, pick)).collect(),
            ..Exhaustive::default()
        }
    }

    /// Move to the next run; `false` when every one was tried. A unit that
    /// ran first and conflicts with one that waited beside it is run behind them next.
    pub(super) fn advance(&mut self) -> bool {
        let Reordered { accessed, firsts, .. } = std::mem::take(&mut self.run);
        for (at, first, beside) in firsts {
            if beside.iter().any(|other| accessed.conflict(&first, other)) {
                self.path[at].0 = 2;
            }
        }
        self.path.truncate(self.depth);
        self.depth = 0;
        while let Some((among, chosen)) = self.path.pop() {
            if chosen + 1 < among {
                self.path.push((among, chosen + 1));
                return true;
            }
        }
        false
    }
}

impl Picker for Exhaustive {
    fn pick(&mut self, among: usize) -> usize {
        if self.depth == self.path.len() {
            self.path.push((among, 0));
        }
        self.depth += 1;
        self.path[self.depth - 1].1.min(among - 1)
    }

    fn next_move(&mut self) {
        self.run.spent = false;
    }

    fn out_of_order(&self) -> bool {
        self.run.out_of_order
    }
}

impl Scheduler for Exhaustive {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        if !self.reorder {
            return 0;
        }
        let run = &mut self.run;
        if let Some((unit, waited)) = &run.behind {
            if ready.iter().any(|ready| waited.contains(&ready.unit)) {
                let other = ready.iter().position(|ready| ready.unit != *unit).unwrap_or(0);
                run.out_of_order |= other != 0;
                return other;
            }
            run.behind = None;
        }
        // A delivery again already runs behind what else waited: it is neither moved nor passed.
        let first = &ready[0].unit;
        let beside: Vec<Unit> = (ready[1..].iter())
            .map(|ready| ready.unit.clone())
            .filter(|unit| unit.task.redelivered().is_none())
            .collect();
        if run.spent || first.task.redelivered().is_some() || beside.is_empty() {
            return 0;
        }
        let at = self.depth;
        self.depth += 1;
        if at == self.path.len() {
            self.path.push((1, 0));
            run.firsts.push((at, first.clone(), beside.clone()));
        }
        if self.path[at].1 == 0 {
            return 0;
        }
        run.spent = true;
        run.out_of_order = true;
        run.behind = Some((first.clone(), beside));
        1
    }

    fn ran(&mut self, unit: &Unit, access: Access) {
        if self.reorder {
            self.run.accessed.ran(unit, access);
        }
    }

    fn tracks_access(&self) -> bool {
        self.reorder
    }
}

/// Every pick and order at random, from a seed: the same seed picks the same.
pub(super) struct Random {
    state: u64,
    pub(super) picked: Vec<usize>,
    /// Whether it ran a unit behind one that was ready before it.
    out_of_order: bool,
}

impl Random {
    pub(super) fn new(seed: u64) -> Random {
        Random {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            picked: Vec::new(),
            out_of_order: false,
        }
    }

    fn below(&mut self, among: usize) -> usize {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % among.max(1)
    }
}

impl Picker for Random {
    fn pick(&mut self, among: usize) -> usize {
        let pick = self.below(among);
        self.picked.push(pick);
        pick
    }

    fn out_of_order(&self) -> bool {
        self.out_of_order
    }
}

impl Scheduler for Random {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        let chosen = self.below(ready.len());
        self.out_of_order |= chosen != 0;
        chosen
    }
    fn ran(&mut self, _: &Unit, _: Access) {}
}

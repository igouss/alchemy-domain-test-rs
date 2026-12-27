use crate::runtime::{AccessSet, Accesses, Ready, Scheduler, Unit};

/// What picks each step of a sequence: its command, the answer each call
/// is given, and, as its scheduler, the order of what is ready.
pub(in crate::verify) trait Picker: Scheduler {
    fn pick(&mut self, among: usize) -> usize;

    /// A command was sent, or the clock moved: what it sets off is a move of its own.
    fn next_move(&mut self) {}

    /// Whether the run so far ran a unit behind one that was ready before it.
    fn out_of_order(&self) -> bool;
}

/// Replays a fixed slice of picks in order, without reordering reactions.
pub(in crate::verify) struct Replay<'a> {
    picks: &'a [usize],
    cursor: usize,
}

impl<'a> Replay<'a> {
    pub(in crate::verify) fn new(picks: &'a [usize]) -> Self {
        Self { picks, cursor: 0 }
    }
}

impl Picker for Replay<'_> {
    fn pick(&mut self, among: usize) -> usize {
        let pick = self.picks.get(self.cursor).copied().unwrap_or(0);
        self.cursor += 1;
        pick.min(among - 1)
    }

    fn out_of_order(&self) -> bool {
        false
    }
}

impl Scheduler for Replay<'_> {
    fn choose(&mut self, _: &[Ready]) -> usize {
        0
    }

    fn ran(&mut self, _: &Unit, _: AccessSet) {}
}

/// Per-move reaction reordering state when [`ScheduleMode::Reorder`] is active.
#[derive(Default)]
enum MoveReorder {
    /// This move has not yet deferred a reaction behind the others waiting with it.
    #[default]
    Available,
    /// `unit` is being held back while any unit in `waited` is still ready.
    Deferring { unit: Unit, waited: Vec<Unit> },
    /// This move has already deferred one reaction and runs remaining work in order.
    Spent,
}

/// How far a run reordered what was ready.
#[derive(Default)]
struct Reordered {
    accessed: Accesses,
    /// Each choice a unit ran first at, by its place in the path, and the units that waited beside it.
    firsts: Vec<(usize, Unit, Vec<Unit>)>,
    move_state: MoveReorder,
    /// Whether the run ran a unit behind one that was ready before it.
    out_of_order: bool,
}

/// Whether an [`Exhaustive`] search runs reactions in order or also tries
/// deferring conflicting reactions behind what waited with them.
enum ScheduleMode {
    InOrder,
    Reorder(Reordered),
}

/// Every pick in turn, depth first: each run replays the picks before the
/// last one that has more to try. What is ready runs in order; with
/// `reorder`, a unit that ran first and conflicts with one that waited
/// beside it is also run behind every unit that waited beside it, once a move.
pub(super) struct Exhaustive {
    path: Vec<(usize, usize)>,
    depth: usize,
    mode: ScheduleMode,
}

impl Exhaustive {
    pub(super) fn new(reorder: bool) -> Exhaustive {
        let mode = if reorder {
            ScheduleMode::Reorder(Reordered::default())
        } else {
            ScheduleMode::InOrder
        };
        Exhaustive { path: Vec::new(), depth: 0, mode }
    }

    /// Move to the next run; `false` when every one was tried. A unit that
    /// ran first and conflicts with one that waited beside it is run behind them next.
    pub(super) fn advance(&mut self) -> bool {
        if let ScheduleMode::Reorder(run) = &mut self.mode {
            let Reordered { accessed, firsts, .. } = std::mem::take(run);
            for (at, first, beside) in firsts {
                if beside.iter().any(|other| accessed.conflict(&first, other)) {
                    self.path[at].0 = 2;
                }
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
        if let ScheduleMode::Reorder(run) = &mut self.mode {
            run.move_state = MoveReorder::Available;
        }
    }

    fn out_of_order(&self) -> bool {
        match &self.mode {
            ScheduleMode::InOrder => false,
            ScheduleMode::Reorder(run) => run.out_of_order,
        }
    }
}

impl Scheduler for Exhaustive {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        let ScheduleMode::Reorder(run) = &mut self.mode else {
            return 0;
        };
        match &run.move_state {
            MoveReorder::Deferring { unit, waited } => {
                if ready.iter().any(|ready| waited.contains(&ready.unit)) {
                    let other = ready.iter().position(|ready| ready.unit != *unit).unwrap_or(0);
                    run.out_of_order |= other != 0;
                    return other;
                }
                run.move_state = MoveReorder::Spent;
                return 0;
            }
            MoveReorder::Spent => return 0,
            MoveReorder::Available => {}
        }
        // A delivery again already runs behind what else waited: it is neither moved nor passed.
        let first = &ready[0].unit;
        let beside: Vec<Unit> = (ready[1..].iter())
            .map(|ready| ready.unit.clone())
            .filter(|unit| unit.task.redelivered().is_none())
            .collect();
        if first.task.redelivered().is_some() || beside.is_empty() {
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
        run.out_of_order = true;
        run.move_state = MoveReorder::Deferring { unit: first.clone(), waited: beside };
        1
    }

    fn ran(&mut self, unit: &Unit, access: AccessSet) {
        if let ScheduleMode::Reorder(run) = &mut self.mode {
            run.accessed.ran(unit, access);
        }
    }

    fn tracks_access(&self) -> bool {
        matches!(self.mode, ScheduleMode::Reorder(_))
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
    fn ran(&mut self, _: &Unit, _: AccessSet) {}
}

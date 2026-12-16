//! What a rule means, as solver formulas a lock file keeps, and whether the
//! rules now allow a state a locked meaning refuses.
//!
//! A rule's meaning is read by running it, as a proof does, over a fresh
//! state (a transition: a fresh step, `before` and `after`, and what it was
//! taken with made as the rule reads it: whether the command is of a type it
//! asks for, and then any one of it; a context any value when the command
//! declares it, absent when it does not; the
//! events, what `decide` records for the command from `before`). Each shape
//! (the choices that built what the rule read: variants, presences, lengths,
//! the command's type) gets the disjunction of the conditions of the paths
//! on which the rule returns `true`, written as SMT-LIB2 with the variables
//! it reads; shapes that mean the same are written once, under each of their
//! keys. Variables are named after the value's path (`state.balance`,
//! `command.amount`, `cx.CurrentActor`), so the text stays the same while
//! the rule and the types do. A rule that reads a command the aggregate does
//! not list, or does what the prover does not follow, is not read.
//!
//! To compare, the current rules are run the same way, and for each path on
//! which they all hold the solver is asked for values that also make the
//! locked formula of that shape false. A model is a state the rules allow
//! now and the locked rule refused: it is built concretely, and the real
//! rules are run on it, before it is reported `Weaker`.

mod step;

use crate::Symbolic;
use crate::aggregate::{Step, Transition};
use crate::prove::prover::explore::{self, End, Finished, Limits, Sort};
use crate::prove::prover::proving::{Entry, checked};
use crate::verify::proving::{Comparison, Meaning};
use crate::{Aggregate, Invariant};
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::rc::Rc;
use step::Fresh;
use z3::ast::Bool;
use z3::{SatResult, Solver};

#[derive(Default)]
struct Shape {
    names: BTreeMap<Rc<str>, Sort>,
    holds: Vec<Bool>,
}

fn key(choices: &[usize]) -> String {
    if choices.is_empty() {
        return "-".to_string();
    }
    let mut out = String::new();
    for (i, choice) in choices.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        let _ = write!(out, "{choice}");
    }
    out
}

/// What a lock reads an aggregate's rules with: the commands it lists, each
/// with the request contexts it declares, to make a fresh step of.
pub(crate) struct Reading<'a, A: Aggregate> {
    pub(crate) commands: &'a [Entry<A>],
    pub(crate) limits: Limits,
}

enum Read<'a, A: Aggregate> {
    Invariant(&'a Invariant<A::State>),
    Transition(&'a Transition<A>, &'a Reading<'a, A>),
}

impl<A: Aggregate> Read<'_, A>
where
    A::State: Symbolic,
{
    fn run(&self) -> bool {
        match self {
            Read::Invariant(rule) => {
                let state = A::State::fresh("state");
                checked(|| (rule.holds)(&state))
            }
            Read::Transition(rule, reading) => {
                let before = A::State::fresh("before");
                let after = A::State::fresh("after");
                let taken = Fresh::new(reading, &before);
                checked(|| (rule.holds)(&Step::new(&before, &after, &taken)))
            }
        }
    }
}

pub(crate) fn meanings<A: Aggregate>(reading: &Reading<'_, A>) -> Vec<(&'static str, Meaning)>
where
    A::State: Symbolic,
{
    let invariants = A::invariants();
    let transitions = A::transitions();
    let mut out = Vec::new();
    for rule in &invariants {
        out.push((rule.name, meaning(&Read::<A>::Invariant(rule), reading.limits)));
    }
    for rule in &transitions {
        out.push((rule.name, meaning(&Read::Transition(rule, reading), reading.limits)));
    }
    out
}

fn meaning<A: Aggregate>(read: &Read<'_, A>, limits: Limits) -> Meaning
where
    A::State: Symbolic,
{
    let mut shapes: BTreeMap<Vec<usize>, Shape> = BTreeMap::new();
    let mut unread: Option<String> = None;
    let summary = explore::explore(
        limits,
        || read.run(),
        |end, finished| {
            let shape = if let Some(shape) = shapes.get_mut(&finished.choices) {
                shape
            } else {
                shapes.entry(finished.choices.clone()).or_default()
            };
            for (name, sort) in &finished.names {
                shape.names.insert(name.clone(), *sort);
            }
            match end {
                End::Returned(true) if finished.path.is_empty() => {
                    shape.holds.push(Bool::from_bool(true));
                }
                End::Returned(true) => shape.holds.push(Bool::and(&finished.path)),
                End::Returned(false) => {}
                End::Died(defect) => {
                    unread.get_or_insert(format!("the rule dies: {defect}"));
                }
                End::NotTranslated(unsupported) => {
                    unread.get_or_insert(unsupported.to_string());
                }
            }
            true
        },
    );
    let unread = unread.or(summary.misread).or(summary.incomplete).or(summary.unknown);
    if let Some(reason) = unread {
        return Meaning::Unread(reason);
    }
    let mut keyed: Vec<(String, &Shape)> =
        shapes.iter().map(|(choices, shape)| (key(choices), shape)).collect();
    keyed.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut written: Vec<(Vec<&str>, String)> = Vec::new();
    for (key, shape) in &keyed {
        let body = shape.body();
        match written.iter_mut().find(|(_, written)| *written == body) {
            Some((keys, _)) => keys.push(key),
            None => written.push((vec![key], body)),
        }
    }
    let mut text = String::new();
    for (keys, body) in &written {
        text.push_str("shape");
        for key in keys {
            text.push(' ');
            text.push_str(key);
        }
        text.push('\n');
        text.push_str(body);
    }
    while text.ends_with(['\n', ' ']) {
        text.pop();
    }
    Meaning::Read(text)
}

impl Shape {
    fn body(&self) -> String {
        let mut text = String::new();
        for (name, sort) in &self.names {
            let _ = writeln!(text, "var {} {name}", sort.word());
        }
        text.push_str("holds ");
        match self.holds.as_slice() {
            [] => text.push_str("false"),
            [one] => write_one_line(&mut text, &one.to_string()),
            many => write_one_line(&mut text, &Bool::or(many).to_string()),
        }
        text.push('\n');
        text
    }
}

/// A formula on one line: each line break z3 wrote, with the indent after
/// it, as one space. SMT-LIB2 reads a line break outside a string literal as
/// a space, and z3 writes one inside a literal as `\u{a}`.
fn write_one_line(out: &mut String, text: &str) {
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(line.trim_start());
    }
}

#[derive(Clone)]
struct Locked {
    names: BTreeMap<String, Sort>,
    holds: String,
}

/// Why a locked text is not a rule's meaning.
enum NotAMeaning {
    Unnamed,
    /// A var of a sort there is none of, by its word.
    NoSort(String),
    /// A var or a formula, before the first shape.
    OutsideAShape(&'static str),
    NotALine(String),
}

impl fmt::Display for NotAMeaning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotAMeaning::Unnamed => f.write_str("a var without a name"),
            NotAMeaning::NoSort(sort) => write!(f, "no sort {sort}"),
            NotAMeaning::OutsideAShape(what) => write!(f, "{what} outside a shape"),
            NotAMeaning::NotALine(line) => write!(f, "{line:?} is not part of a rule's meaning"),
        }
    }
}

/// Each shape's locked meaning, by key: a shape written once under several
/// keys is each of theirs.
fn parse(text: &str) -> Result<BTreeMap<String, Locked>, NotAMeaning> {
    let mut shapes = BTreeMap::new();
    let mut current: Option<(&str, Locked)> = None;
    let done = |(keys, shape): (&str, Locked), shapes: &mut BTreeMap<String, Locked>| {
        for key in keys.split(' ') {
            shapes.insert(key.to_string(), shape.clone());
        }
    };
    for line in text.lines() {
        if let Some(keys) = line.strip_prefix("shape ") {
            if let Some(shape) = current.take() {
                done(shape, &mut shapes);
            }
            current = Some((keys, Locked { names: BTreeMap::new(), holds: String::new() }));
        } else if let Some(rest) = line.strip_prefix("var ") {
            let (sort, name) = rest.split_once(' ').ok_or(NotAMeaning::Unnamed)?;
            let sort = Sort::from_word(sort).ok_or_else(|| NotAMeaning::NoSort(sort.into()))?;
            let (_, shape) = current.as_mut().ok_or(NotAMeaning::OutsideAShape("a var"))?;
            shape.names.insert(name.to_string(), sort);
        } else if let Some(holds) = line.strip_prefix("holds ") {
            let (_, shape) = current.as_mut().ok_or(NotAMeaning::OutsideAShape("a formula"))?;
            holds.clone_into(&mut shape.holds);
        } else {
            return Err(NotAMeaning::NotALine(line.to_string()));
        }
    }
    if let Some(shape) = current {
        done(shape, &mut shapes);
    }
    Ok(shapes)
}

/// Whether the aggregate's rules now allow a state (a step, for a
/// transition) the locked meaning of `rule` refuses.
pub(crate) fn compare<A: Aggregate>(
    reading: &Reading<'_, A>,
    rule: &str,
    locked: &str,
) -> Comparison
where
    A::State: Symbolic,
{
    let limits = reading.limits;
    let locked = match parse(locked) {
        Ok(locked) => locked,
        Err(not_a_meaning) => return Comparison::Unknown(not_a_meaning.to_string()),
    };
    let invariants = A::invariants();
    let transitions = A::transitions();
    let allowed = |state: &A::State| invariants.iter().all(|i| checked(|| (i.holds)(state)));
    if invariants.iter().any(|i| i.name == rule) {
        let body = || {
            let state = A::State::fresh("state");
            allowed(&state)
        };
        let show = |finished: &Finished, model| {
            finished.build(model, || {
                let state = A::State::fresh("state");
                allowed(&state).then(|| format!("{state:?}"))
            })
        };
        weaker(limits, &locked, body, show)
    } else if let Some(transition) = transitions.iter().find(|t| t.name == rule) {
        let holds = |before: &A::State, after: &A::State, taken: &Fresh<'_, A>| {
            allowed(before)
                && allowed(after)
                && checked(|| (transition.holds)(&Step::new(before, after, taken)))
        };
        let body = || {
            let before = A::State::fresh("before");
            let after = A::State::fresh("after");
            holds(&before, &after, &Fresh::new(reading, &before))
        };
        let show = |finished: &Finished, model| {
            finished.build(model, || {
                let before = A::State::fresh("before");
                let after = A::State::fresh("after");
                let taken = Fresh::new(reading, &before);
                (holds(&before, &after, &taken))
                    .then(|| format!("{before:?} → {after:?}{}", taken.shown()))
            })
        };
        weaker(limits, &locked, body, show)
    } else {
        Comparison::Unknown(format!("{} has no rule {rule} now", A::NAME))
    }
}

/// Look for a path the current rules allow that the locked formula of its shape refuses.
fn weaker(
    limits: Limits,
    locked: &BTreeMap<String, Locked>,
    body: impl Fn() -> bool,
    show: impl Fn(&Finished, z3::Model) -> Option<String>,
) -> Comparison {
    let mut found: Option<String> = None;
    let mut unknown: Option<String> = None;
    let summary = explore::explore(limits, body, |end, finished| {
        match end {
            End::Returned(true) => {}
            End::Returned(false) => return true,
            End::Died(defect) => {
                unknown.get_or_insert(format!("the rules die: {defect}"));
                return true;
            }
            End::NotTranslated(unsupported) => {
                unknown.get_or_insert(unsupported.to_string());
                return true;
            }
        }
        let shape = key(&finished.choices);
        let Some(old) = locked.get(&shape) else {
            unknown.get_or_insert(format!(
                "the state has a shape ({shape}) the locked rule did not: did its type change?"
            ));
            return true;
        };
        if let Some((name, _)) = old.names.iter().find(|(name, sort)| {
            !finished.names.iter().any(|(n, s)| &**n == name.as_str() && s == *sort)
        }) {
            unknown.get_or_insert(format!(
                "the locked rule reads {name}, which the state does not have now"
            ));
            return true;
        }
        let solver = Solver::new();
        let mut source = String::new();
        for (name, sort) in &old.names {
            let _ = writeln!(source, "(declare-const |{name}| {})", sort.smt());
        }
        let _ = writeln!(source, "(assert (not {}))", old.holds);
        if let Err(error) = solver.load_smtlib2(source) {
            unknown.get_or_insert(format!("the locked formula does not read back: {error:?}"));
            return true;
        }
        for condition in &finished.path {
            solver.assert(condition);
        }
        match solver.check() {
            SatResult::Unsat => true,
            SatResult::Unknown => {
                unknown.get_or_insert("the solver could not compare them".to_string());
                true
            }
            SatResult::Sat => {
                let shown = finished
                    .model_in(&solver)
                    .ok()
                    .and_then(|model| explore::quietly(|| show(finished, model)).ok().flatten());
                if let Some(state) = shown {
                    found = Some(state);
                    false
                } else {
                    unknown.get_or_insert(
                        "the state the solver found is not one the real rules allow".to_string(),
                    );
                    true
                }
            }
        }
    });
    if let Some(state) = found {
        return Comparison::Weaker { state };
    }
    match unknown.or(summary.misread).or(summary.incomplete).or(summary.unknown) {
        Some(reason) => Comparison::Unknown(reason),
        None => Comparison::Kept,
    }
}

#[cfg(test)]
mod tests {
    use super::write_one_line;
    use z3::ast::String as Text;
    use z3::{SatResult, Solver};

    #[test]
    fn a_line_break_in_a_string_literal_survives_one_line() {
        let text = Text::new_const("text");
        let literal: Text = "a\nb".parse().expect("a string literal");
        let mut formula = String::new();
        write_one_line(&mut formula, &text.eq(&literal).to_string());
        assert!(!formula.contains('\n'), "{formula}");
        let solver = Solver::new();
        solver
            .load_smtlib2(format!("(declare-const text String)\n(assert {formula})"))
            .expect("the formula reads back");
        solver.assert(text.eq(&literal).not());
        assert_eq!(solver.check(), SatResult::Unsat, "{formula}");
    }
}

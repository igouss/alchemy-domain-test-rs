//! What a rule means, as solver formulas a lock file keeps, and whether the
//! rules now allow a state a locked meaning refuses.
//!
//! A rule's meaning is read by running it, as a proof does, over a fresh
//! state (a transition: a fresh step, `before` and `after`, and the command
//! and each request context made as the rule reads them: whether the command
//! is of a type it asks for, and then any one of it; a context absent, or any
//! value). Each shape (the choices that built what the rule read: variants,
//! presences, lengths, the command's type) gets the disjunction of the
//! conditions of the paths on which the rule returns `true`, written as
//! SMT-LIB2 with the variables it reads. Variables are named after the
//! value's path (`state.balance`, `command.amount`, `cx.CurrentActor`), so
//! the text stays the same while the rule and the types do. A rule that
//! reads the events, or a command the aggregate does not list, is not read.
//!
//! To compare, the current rules are run the same way, and for each path on
//! which they all hold the solver is asked for values that also make the
//! locked formula of that shape false. A model is a state the rules allow
//! now and the locked rule refused: it is built concretely, and the real
//! rules are run on it, before it is reported `Weaker`.

use crate::explore::{self, End, Finished, Limits, Sort};
use crate::prove::{Context, Entry, Shown, checked};
use alchemy_domain_test::aggregate::{Aggregate, Invariant, Step, StepInputs, Transition};
use alchemy_domain_test::dynamic::ServiceKey;
use alchemy_domain_test::symbolic::{Symbolic, choose};
use alchemy_domain_test::verify::prover::{Comparison, Meaning};
use std::any::{Any, TypeId};
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use z3::ast::Bool;
use z3::{SatResult, Solver};

/// One shape's formula: the variables it reads and when the rule holds.
#[derive(Default)]
struct Shape {
    names: BTreeMap<String, Sort>,
    holds: Vec<Bool>,
}

fn key(choices: &[usize]) -> String {
    if choices.is_empty() {
        "-".to_string()
    } else {
        choices.iter().map(ToString::to_string).collect::<Vec<_>>().join(".")
    }
}

/// What a lock reads an aggregate's rules with: the commands it lists and
/// the request contexts its proof declares, to make a fresh step of.
pub(crate) struct Reading<'a, A: Aggregate> {
    pub(crate) commands: &'a [Entry<A>],
    pub(crate) contexts: &'a [Context],
    pub(crate) limits: Limits,
}

/// What a fresh step was taken with, each part made as a rule reads it: the
/// command, once the rule asks whether it is of a type the aggregate lists
/// (it is, any one of it, or it is not), and each context it reads (absent,
/// or any value).
struct Fresh<'a, A: Aggregate> {
    reading: &'a Reading<'a, A>,
    command: OnceCell<Box<dyn Shown>>,
    /// The types the rule asked for that the command is not.
    not: RefCell<Vec<TypeId>>,
    contexts: Vec<OnceCell<Option<Box<dyn Shown>>>>,
}

impl<'a, A: Aggregate> Fresh<'a, A> {
    fn new(reading: &'a Reading<'a, A>) -> Self {
        Fresh {
            reading,
            command: OnceCell::new(),
            not: RefCell::new(Vec::new()),
            contexts: reading.contexts.iter().map(|_| OnceCell::new()).collect(),
        }
    }

    /// What the rule read of the command and the contexts, as a counterexample shows it.
    fn shown(&self) -> String {
        let mut text = String::new();
        if let Some(command) = self.command.get() {
            let _ = write!(text, " on {command:?}");
        }
        for (context, read) in self.reading.contexts.iter().zip(&self.contexts) {
            match read.get() {
                Some(Some(value)) => {
                    let _ = write!(text, " with {value:?}");
                }
                Some(None) => {
                    let _ = write!(text, " without {}", context.of.name);
                }
                None => {}
            }
        }
        text
    }
}

impl<A: Aggregate> StepInputs<A::Event> for Fresh<'_, A> {
    fn command(&self, ty: TypeId) -> Option<&dyn Any> {
        if let Some(command) = self.command.get() {
            let command: &dyn Any = &**command;
            return (command.type_id() == ty).then_some(command);
        }
        if self.not.borrow().contains(&ty) {
            return None;
        }
        let Some(entry) = self.reading.commands.iter().find(|entry| entry.id == ty) else {
            explore::unsupported(
                format!("the rule reads a command {} does not list", A::NAME),
                None,
            )
        };
        if choose(2) == 1 {
            let command: &dyn Any = &**self.command.get_or_init(|| (entry.fresh)("command"));
            Some(command)
        } else {
            self.not.borrow_mut().push(ty);
            None
        }
    }

    fn events(&self) -> &[A::Event] {
        explore::unsupported("the rule reads the events a step recorded", None)
    }

    fn service(&self, key: &ServiceKey) -> Option<&dyn Any> {
        let at = self.reading.contexts.iter().position(|context| context.key == *key)?;
        let context = &self.reading.contexts[at];
        let value = self.contexts[at].get_or_init(|| context.alone());
        value.as_deref().map(|value| value as &dyn Any)
    }
}

/// How a rule is read over fresh values.
enum Read<'a, A: Aggregate> {
    Invariant(&'a Invariant<A::State>),
    Transition(&'a Transition<A>, &'a Reading<'a, A>),
}

impl<A: Aggregate> Read<'_, A>
where
    A::State: Symbolic,
{
    /// The fresh values, and whether the rule holds of them.
    fn run(&self) -> bool {
        match self {
            Read::Invariant(rule) => {
                let state = A::State::fresh("state");
                checked(|| (rule.holds)(&state))
            }
            Read::Transition(rule, reading) => {
                let before = A::State::fresh("before");
                let after = A::State::fresh("after");
                let taken = Fresh::new(reading);
                checked(|| (rule.holds)(&Step::new(&before, &after, &taken)))
            }
        }
    }
}

/// Each rule's meaning, by name.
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
    let mut shapes: BTreeMap<String, Shape> = BTreeMap::new();
    let mut unread: Option<String> = None;
    let summary = explore::explore(
        limits,
        || read.run(),
        |end, finished| {
            let shape = shapes.entry(key(&finished.choices)).or_default();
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
    let mut text = String::new();
    for (key, shape) in &shapes {
        let _ = writeln!(text, "shape {key}");
        for (name, sort) in &shape.names {
            let _ = writeln!(text, "var {} {name}", sort.word());
        }
        let holds = match shape.holds.as_slice() {
            [] => "false".to_string(),
            [one] => one_line(&one.to_string()),
            many => one_line(&Bool::or(many).to_string()),
        };
        let _ = writeln!(text, "holds {holds}");
    }
    Meaning::Read(text.trim_end().to_string())
}

/// A formula on one line. SMT-LIB2 reads a line break outside a string
/// literal as a space, and z3 writes one inside a literal as `\u{a}`.
fn one_line(text: &str) -> String {
    text.replace('\n', " ")
}

/// A locked meaning, read back.
struct Locked {
    names: BTreeMap<String, Sort>,
    holds: String,
}

fn parse(text: &str) -> Result<BTreeMap<String, Locked>, String> {
    let mut shapes = BTreeMap::new();
    let mut current: Option<(String, Locked)> = None;
    for line in text.lines() {
        if let Some(key) = line.strip_prefix("shape ") {
            if let Some((key, shape)) = current.take() {
                shapes.insert(key, shape);
            }
            current =
                Some((key.to_string(), Locked { names: BTreeMap::new(), holds: String::new() }));
        } else if let Some(rest) = line.strip_prefix("var ") {
            let (sort, name) = rest.split_once(' ').ok_or("a var without a name")?;
            let sort = Sort::from_word(sort).ok_or_else(|| format!("no sort {sort}"))?;
            let (_, shape) = current.as_mut().ok_or("a var outside a shape")?;
            shape.names.insert(name.to_string(), sort);
        } else if let Some(holds) = line.strip_prefix("holds ") {
            let (_, shape) = current.as_mut().ok_or("a formula outside a shape")?;
            holds.clone_into(&mut shape.holds);
        } else {
            return Err(format!("{line:?} is not part of a rule's meaning"));
        }
    }
    if let Some((key, shape)) = current {
        shapes.insert(key, shape);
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
        Err(reason) => return Comparison::Unknown(reason),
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
            holds(&before, &after, &Fresh::new(reading))
        };
        let show = |finished: &Finished, model| {
            finished.build(model, || {
                let before = A::State::fresh("before");
                let after = A::State::fresh("after");
                let taken = Fresh::new(reading);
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
        if let Some((name, _)) = old
            .names
            .iter()
            .find(|(name, sort)| !finished.names.iter().any(|(n, s)| n == *name && s == *sort))
        {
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
    use super::one_line;
    use z3::ast::String as Text;
    use z3::{SatResult, Solver};

    #[test]
    fn a_line_break_in_a_string_literal_survives_one_line() {
        let text = Text::new_const("text");
        let literal: Text = "a\nb".parse().expect("a string literal");
        let formula = one_line(&text.eq(&literal).to_string());
        assert!(!formula.contains('\n'), "{formula}");
        let solver = Solver::new();
        solver
            .load_smtlib2(format!("(declare-const text String)\n(assert {formula})"))
            .expect("the formula reads back");
        solver.assert(text.eq(&literal).not());
        assert_eq!(solver.check(), SatResult::Unsat, "{formula}");
    }
}

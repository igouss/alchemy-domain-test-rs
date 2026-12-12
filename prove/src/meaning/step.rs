//! A fresh step, for a transition's meaning: each part of what it was taken
//! with made as the rule reads it.

use super::Reading;
use crate::explore;
use crate::prove::{Context, Entry, Shown, clock, decide_cx, sent};
use alchemy_domain_test::aggregate::{Aggregate, StepInputs};
use alchemy_domain_test::dynamic::ServiceKey;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::symbolic::choose;
use std::any::{Any, TypeId};
use std::cell::{OnceCell, RefCell};
use std::fmt::Write as _;
use std::panic;
use std::rc::Rc;

/// What a fresh step was taken with, each part made as a rule reads it: the
/// command, once the rule asks whether it is of a type the aggregate lists
/// (it is, any one of it, or it is not); each request context it reads (any
/// value when the command declares it, absent when it does not); and the
/// events, what `decide` records for the command from `before`, sent with
/// those contexts.
pub(super) struct Fresh<'a, A: Aggregate> {
    reading: &'a Reading<'a, A>,
    before: &'a A::State,
    command: OnceCell<(&'a Entry<A>, Box<dyn Shown>)>,
    /// The commands the step's command is not: types the rule asked for
    /// that it is not, and those that disagree with a context's presence.
    not: RefCell<Vec<TypeId>>,
    /// Every request context a command the aggregate lists declares, each once.
    known: Vec<&'a Context>,
    contexts: Vec<OnceCell<Option<Rc<dyn Shown>>>>,
    events: OnceCell<Vec<A::Event>>,
}

impl<'a, A: Aggregate> Fresh<'a, A> {
    pub(super) fn new(reading: &'a Reading<'a, A>, before: &'a A::State) -> Self {
        let mut known: Vec<&Context> = Vec::new();
        for context in reading.commands.iter().flat_map(|entry| &entry.contexts) {
            if !known.iter().any(|seen| seen.of == context.of) {
                known.push(context);
            }
        }
        Fresh {
            reading,
            before,
            command: OnceCell::new(),
            not: RefCell::new(Vec::new()),
            contexts: known.iter().map(|_| OnceCell::new()).collect(),
            known,
            events: OnceCell::new(),
        }
    }

    /// What the rule read of the command, the events and the contexts, as a
    /// counterexample shows it.
    pub(super) fn shown(&self) -> String {
        let mut text = String::new();
        if let Some((_, command)) = self.command.get() {
            let _ = write!(text, " on {command:?}");
        }
        if let Some(events) = self.events.get() {
            let _ = write!(text, " recording {events:?}");
        }
        for (context, read) in self.known.iter().zip(&self.contexts) {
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

    /// The command the step was taken with: the one the rule read, or else
    /// any one of a type the aggregate lists that the rule did not find it is not.
    fn any_command(&self) -> &(&'a Entry<A>, Box<dyn Shown>) {
        self.command.get_or_init(|| {
            let not = self.not.borrow();
            let open: Vec<&Entry<A>> =
                self.reading.commands.iter().filter(|entry| !not.contains(&entry.id)).collect();
            let entry = match open.as_slice() {
                [] => explore::unsupported(
                    format!("the rule reads the events of a command {} does not list", A::NAME),
                    None,
                ),
                [one] => one,
                many => many[choose(many.len())],
            };
            (entry, (entry.fresh)("command"))
        })
    }

    /// The context at `at`, made as the rule or `decide` first reads it:
    /// any value when the step's command declares it, else absent.
    fn context(&self, at: usize) -> Option<&Rc<dyn Shown>> {
        self.contexts[at].get_or_init(|| self.declared(at).then(|| self.known[at].alone())).as_ref()
    }

    /// Whether the step's command declares the context at `at`: as the command
    /// the rule read does, or else as the solver chooses among the commands
    /// the step may still be, which it narrows to those that agree.
    fn declared(&self, at: usize) -> bool {
        let of = &self.known[at].of;
        let declares = |entry: &Entry<A>| entry.contexts.iter().any(|context| context.of == *of);
        if let Some((entry, _)) = self.command.get() {
            return declares(entry);
        }
        let mut not = self.not.borrow_mut();
        let (with, without): (Vec<&Entry<A>>, Vec<&Entry<A>>) = (self.reading.commands.iter())
            .filter(|entry| !not.contains(&entry.id))
            .partition(|entry| declares(entry));
        let present = match (with.is_empty(), without.is_empty()) {
            (true, _) => false,
            (false, true) => true,
            (false, false) => choose(2) == 1,
        };
        not.extend((if present { without } else { with }).iter().map(|entry| entry.id));
        present
    }

    /// What `decide` records for the step's command from `before`, at any
    /// time, sent under any id and with the step's contexts. A step it
    /// rejects, records nothing on or dies on holds no rule to it: the path
    /// is left out.
    fn recorded(&self) -> Vec<A::Event> {
        let (entry, command) = self.any_command();
        let now = clock();
        let sent = sent();
        let mut services = Services::default();
        for (at, context) in self.known.iter().enumerate() {
            if let Some(value) = self.context(at) {
                services = context.with_value(services, value.clone());
            }
        }
        let command: &dyn Any = &**command;
        let cx = decide_cx(now, sent, &services);
        match explore::quietly(|| (entry.decide)(self.before, command, &cx)) {
            Ok(Some(events)) if !events.is_empty() => events,
            Err(payload) if explore::is_control(&*payload) => panic::resume_unwind(payload),
            Ok(_) | Err(_) => explore::left_out(),
        }
    }
}

impl<A: Aggregate> StepInputs<A::Event> for Fresh<'_, A> {
    fn command(&self, ty: TypeId) -> Option<&dyn Any> {
        if let Some((_, command)) = self.command.get() {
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
            let (_, command) = self.command.get_or_init(|| (entry, (entry.fresh)("command")));
            let command: &dyn Any = &**command;
            Some(command)
        } else {
            self.not.borrow_mut().push(ty);
            None
        }
    }

    fn events(&self) -> &[A::Event] {
        self.events.get_or_init(|| self.recorded())
    }

    fn service(&self, key: &ServiceKey) -> Option<&dyn Any> {
        let at = self.known.iter().position(|context| context.of.key == *key)?;
        let value: &dyn Any = &**self.context(at)?;
        Some(value)
    }
}

//! A fresh step, for a transition's meaning: each part of what it was taken
//! with made as the rule reads it.

use super::Reading;
use crate::explore;
use crate::prove::{Entry, Shown, clock, decide_cx, sent};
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
/// (it is, any one of it, or it is not); each context it reads (absent, or
/// any value); and the events, what `decide` records for the command from
/// `before`, sent with those contexts.
pub(super) struct Fresh<'a, A: Aggregate> {
    reading: &'a Reading<'a, A>,
    before: &'a A::State,
    command: OnceCell<(&'a Entry<A>, Box<dyn Shown>)>,
    /// The types the rule asked for that the command is not.
    not: RefCell<Vec<TypeId>>,
    contexts: Vec<OnceCell<Option<Rc<dyn Shown>>>>,
    events: OnceCell<Vec<A::Event>>,
}

impl<'a, A: Aggregate> Fresh<'a, A> {
    pub(super) fn new(reading: &'a Reading<'a, A>, before: &'a A::State) -> Self {
        Fresh {
            reading,
            before,
            command: OnceCell::new(),
            not: RefCell::new(Vec::new()),
            contexts: reading.contexts.iter().map(|_| OnceCell::new()).collect(),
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

    /// The context at `at`, made as the rule or `decide` first reads it.
    fn context(&self, at: usize) -> Option<&Rc<dyn Shown>> {
        self.contexts[at].get_or_init(|| self.reading.contexts[at].alone()).as_ref()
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
        for (at, context) in self.reading.contexts.iter().enumerate() {
            if let Some(value) = self.context(at) {
                services = services.with_service(context.key.clone(), value.clone());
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
        let at = self.reading.contexts.iter().position(|context| context.key == *key)?;
        let value: &dyn Any = &**self.context(at)?;
        Some(value)
    }
}

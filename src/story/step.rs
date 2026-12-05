use crate::domain::{Aggregate, Command, Operation, Ref, Services};
use crate::model::ModelDef;
use crate::runtime::{Answer, Call, Inner, RunStatus, Shared, dispatch, undefined};
use crate::time::{ClockAt, format_duration};
use crate::value::{Opaque, brief, clip, short_type_name, summarize_all};
use std::any::{Any, TypeId};
use std::fmt::Debug;
use std::rc::Rc;
use std::time::Duration;

use super::{ExpectedEvents, StepFailed};

/// The command a `when` is about to send, as [`Scenario::provide_with`](super::Scenario::provide_with) sees it.
#[derive(Clone, Copy)]
pub struct Sent<'a> {
    /// The command's name: its type's.
    pub command: &'static str,
    /// The aggregate the command is for, and the id of the instance.
    pub aggregate: &'static str,
    pub id: &'a str,
    pub(super) payload: &'a dyn Any,
}

impl Sent<'_> {
    /// The command itself, when it is a `C`.
    #[must_use]
    pub fn payload<C: Command>(&self) -> Option<&C> {
        self.payload.downcast_ref()
    }
}

#[derive(Clone)]
pub(super) struct StreamId {
    pub(super) aggregate: &'static str,
    pub(super) id: String,
}

impl StreamId {
    pub(super) fn of<A: Aggregate>(instance: &Ref<A>) -> StreamId {
        StreamId {
            aggregate: A::NAME,
            id: instance.id().to_string(),
        }
    }
    pub(super) fn name(&self) -> String {
        format!("{}/{}", self.aggregate, self.id)
    }
}

#[derive(Clone)]
pub(crate) enum Outcome {
    /// With the reply.
    Accepted(Rc<dyn Opaque>),
    /// With the rejection.
    Rejected(Rc<dyn Opaque>),
}

/// A command, for the runner that does not know its type.
pub(crate) trait AnyCommand: Debug {
    fn name(&self) -> &'static str;
    fn aggregate(&self) -> &'static str;
    /// The id of the instance it is for.
    fn instance(&self) -> String;
    /// Why the model cannot decide it at all, if it cannot.
    fn undefined(&self, model: &ModelDef) -> Option<String>;
    fn send(&self, rt: &Shared, command_id: &str, services: &Services) -> Result<Outcome, String>;
    fn payload(&self) -> &dyn Any;
}

impl<C: Command> AnyCommand for C {
    fn name(&self) -> &'static str {
        short_type_name::<C>()
    }
    fn aggregate(&self) -> &'static str {
        <C::Aggregate as Aggregate>::NAME
    }
    fn instance(&self) -> String {
        self.target()
    }
    fn undefined(&self, model: &ModelDef) -> Option<String> {
        undefined::<C>(model)
    }
    fn send(&self, rt: &Shared, command_id: &str, services: &Services) -> Result<Outcome, String> {
        dispatch(rt, self, command_id, services).map(|outcome| match outcome {
            Ok(receipt) => Outcome::Accepted(Rc::new(receipt.reply)),
            Err(rejection) => Outcome::Rejected(Rc::new(rejection)),
        })
    }
    fn payload(&self) -> &dyn Any {
        self
    }
}

/// What a `state` or a `view` step expects.
#[derive(Clone)]
pub(super) enum Check {
    Equals(Rc<dyn Opaque>),
    Holds(Rc<dyn Fn(&dyn Any) -> bool>),
}

impl Check {
    pub(super) fn holds<T: 'static>(holds: impl Fn(&T) -> bool + 'static) -> Check {
        Check::Holds(Rc::new(move |state| {
            state.downcast_ref::<T>().is_some_and(&holds)
        }))
    }

    pub(super) fn expected(&self) -> String {
        match self {
            Check::Equals(expected) => brief(expected),
            Check::Holds(_) => "a state that passes the check".to_string(),
        }
    }

    /// Hold `actual` against the check: the step's failure, when it does not pass.
    pub(super) fn verify(
        &self,
        label: &str,
        actual: &dyn Opaque,
        fail: impl Fn(String) -> StepFailed,
    ) -> Result<(), StepFailed> {
        let message = match self {
            Check::Equals(expected) if expected.same(actual) => return Ok(()),
            Check::Holds(holds) if holds(actual.as_any()) => return Ok(()),
            Check::Equals(expected) => {
                format!("{label}\n  expected {expected:?}\n  actual   {actual:?}")
            }
            Check::Holds(_) => format!("{label} does not pass the check\n  actual   {actual:?}"),
        };
        Err(fail(message)
            .compared(self.expected(), brief(&actual))
            .labelled(label))
    }
}

/// How a `saga` step's expectation fails: what it expected, and where the run is.
pub(super) type SagaCheck = Rc<dyn Fn(Option<&RunStatus>) -> Result<(), (String, String)>>;

#[derive(Clone)]
pub(super) struct Op {
    pub(super) id: TypeId,
    pub(super) system: &'static str,
    pub(super) operation: &'static str,
    pub(super) tag: Option<String>,
}

impl Op {
    pub(super) fn of<O: Operation>(tag: Option<&str>) -> Op {
        Op {
            id: TypeId::of::<O>(),
            system: O::SYSTEM,
            operation: O::NAME,
            tag: tag.map(str::to_string),
        }
    }
    pub(super) fn name(&self) -> String {
        format!("{}.{}", self.system, self.operation)
    }
    pub(super) fn call_name(&self) -> String {
        match &self.tag {
            Some(tag) => format!("\"{tag}\" {}", self.name()),
            None => self.name(),
        }
    }
    pub(super) fn is<T>(&self, call: &Call<T>) -> bool {
        call.operation == self.id
    }

    /// Check the earliest call to the operation that no step has checked and
    /// whose arguments pass; when there is none, the arguments of every call to it.
    pub(super) fn check<T>(
        &self,
        calls: &mut [Call<T>],
        matches: &dyn Fn(&dyn Any) -> bool,
    ) -> Result<(), String> {
        let found = calls
            .iter_mut()
            .find(|call| self.is(call) && !call.expected && matches(call.args.as_any()));
        if let Some(call) = found {
            call.expected = true;
            call.tag.clone_from(&self.tag);
            return Ok(());
        }
        let made: Vec<_> = calls
            .iter()
            .filter(|call| self.is(call))
            .map(|call| &call.args)
            .collect();
        Err(format!("{made:?}"))
    }

    /// The call a step is about: the one its tag names, or the only one to its
    /// operation. `kind` and `verb` word the failure: a `pending` call to
    /// `answer`, an `unasserted` one to `assert`.
    pub(super) fn find<T>(
        &self,
        calls: &[Call<T>],
        kind: &str,
        verb: &str,
    ) -> Result<usize, String> {
        let name = self.name();
        let at = if let Some(tag) = &self.tag {
            let Some(at) = calls.iter().position(|call| call.tag.as_ref() == Some(tag)) else {
                let tags: Vec<String> = calls
                    .iter()
                    .filter_map(|call| call.tag.as_ref().map(|tag| format!("\"{tag}\"")))
                    .collect();
                return Err(format!(
                    "no {kind} call is named \"{tag}\"; named: {}",
                    summarize_all(&tags, "none")
                ));
            };
            let call = &calls[at];
            if !self.is(call) {
                return Err(format!(
                    "\"{tag}\" names a call to {}.{}, not {name}",
                    call.system, call.op
                ));
            }
            at
        } else {
            let mut to_it = calls.iter().enumerate().filter(|(_, call)| self.is(call));
            match (to_it.next(), to_it.count()) {
                (None, _) => return Err(format!("no {kind} call to {name}")),
                (Some((at, _)), 0) => at,
                (Some(_), more) => {
                    return Err(format!(
                        "{} {kind} calls to {name}; name each with call_as(\"<tag>\", ...) and {verb} it by tag",
                        more + 1
                    ));
                }
            }
        };
        if calls[at].expected {
            Ok(at)
        } else {
            Err(format!(
                "{} is {verb}ed before a call step checks its arguments",
                calls[at].shown()
            ))
        }
    }
}

/// Whether a `call_as` step already gave a call this name.
pub(super) fn named<T>(calls: &[Call<T>], tag: &str) -> bool {
    calls.iter().any(|call| call.tag.as_deref() == Some(tag))
}

/// Calls, on one line of a failure.
pub(super) fn shown<T>(calls: &[Call<T>]) -> String {
    calls.iter().map(Call::shown).collect::<Vec<_>>().join(", ")
}

pub(super) type Provider = Rc<dyn Fn(&Sent<'_>) -> Result<Rc<dyn Any>, String>>;

#[derive(Clone)]
pub(super) enum Step {
    Given {
        stream: StreamId,
        /// The events, on one line.
        shown: String,
        /// Records the events, and answers with the stream's length.
        commit: Rc<dyn Fn(&mut Inner) -> usize>,
    },
    When {
        command: Rc<dyn AnyCommand>,
    },
    Then {
        stream: StreamId,
        events: Rc<dyn ExpectedEvents>,
    },
    Rejected {
        rejection: Rc<dyn Opaque>,
    },
    Replied {
        reply: Rc<dyn Opaque>,
    },
    State {
        stream: StreamId,
        check: Check,
    },
    View {
        view: &'static str,
        key: String,
        check: Option<Check>,
    },
    Call {
        op: Op,
        /// Whether these are the arguments the step expects.
        matches: Rc<dyn Fn(&dyn Any) -> bool>,
    },
    Answer {
        op: Op,
        answer: Answer,
    },
    Returned {
        op: Op,
        /// A `Result` of the operation's output and error.
        expected: Rc<dyn Opaque>,
    },
    Clock {
        at: ClockAt,
    },
    Advance {
        by: Duration,
    },
    Start {
        saga: &'static str,
        key: String,
        start: Rc<dyn Fn(&Shared, &Services)>,
    },
    Signal {
        saga: &'static str,
        key: String,
        signal: &'static str,
        value: Rc<dyn Opaque>,
    },
    Saga {
        saga: &'static str,
        key: String,
        /// The expected status, without what it holds.
        status: &'static str,
        check: SagaCheck,
    },
    Provide {
        service: &'static str,
        id: TypeId,
        value: Rc<dyn Any>,
    },
    ProvideWith {
        service: &'static str,
        id: TypeId,
        make: Provider,
    },
}

impl Step {
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Step::Given { .. } => "Given",
            Step::When { .. } => "When",
            Step::Then { .. } => "Then",
            Step::Rejected { .. } => "Rejected",
            Step::Replied { .. } => "Replied",
            Step::State { .. } => "State",
            Step::View { .. } => "View",
            Step::Call { .. } => "Call",
            Step::Answer { .. } => "Answer",
            Step::Returned { .. } => "Returned",
            Step::Clock { .. } => "Clock",
            Step::Advance { .. } => "Advance",
            Step::Start { .. } => "Start",
            Step::Signal { .. } => "Signal",
            Step::Saga { .. } => "Saga",
            Step::Provide { .. } | Step::ProvideWith { .. } => "Provide",
        }
    }

    /// A one-line summary of the step, before it runs.
    pub(super) fn describe(&self) -> String {
        let checked = |check: &Check| match check {
            Check::Equals(expected) => format!(": {}", brief(expected)),
            Check::Holds(_) => String::new(),
        };
        match self {
            Step::Given { stream, shown, .. } => format!("{}: {shown}", stream.name()),
            Step::When { command } => brief(command),
            Step::Then { stream, events } => {
                format!("{}: {}", stream.name(), shown_events(&**events))
            }
            Step::Rejected { rejection } => brief(rejection),
            Step::Replied { reply } => brief(reply),
            Step::State { stream, check } => format!("{}{}", stream.name(), checked(check)),
            Step::View { view, key, check } => format!(
                "{view}({key}){}",
                check.as_ref().map_or(": none".to_string(), checked)
            ),
            Step::Call { op, .. } => op.call_name(),
            Step::Answer { op, answer } => format!(
                "{} → {}",
                op.call_name(),
                match answer {
                    Answer::Success(value) => brief(value),
                    Answer::Failure(error) => format!("fail {}", brief(error)),
                    Answer::Die(_) => "die".to_string(),
                }
            ),
            Step::Returned { op, expected } => format!("{} → {}", op.call_name(), brief(expected)),
            Step::Clock { at } => match at {
                ClockAt::At(at) => at.to_iso(),
                ClockAt::Invalid(text) => text.clone(),
            },
            Step::Advance { by } => format!("+{}", format_duration(*by)),
            Step::Start { saga, key, .. } => format!("{saga} {key:?}"),
            Step::Signal {
                saga,
                key,
                signal,
                value,
            } => format!("{saga} {key:?}: {signal} = {}", brief(value)),
            Step::Saga {
                saga, key, status, ..
            } => format!("{saga} {key:?}: {status}"),
            Step::Provide { service, .. } => (*service).to_string(),
            Step::ProvideWith { service, .. } => format!("{service} = (computed at each when)"),
        }
    }
}

/// The events a `then` expects, on one line of a report.
pub(super) fn shown_events(events: &dyn ExpectedEvents) -> String {
    if events.is_nothing() {
        "nothing new".to_string()
    } else {
        clip(&events.show(), 80)
    }
}

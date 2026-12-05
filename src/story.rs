//! Given / when / then specifications of a model, run against the real model
//! in memory.
//!
//! Policies, sagas and views run for real. Calls to stubbed external
//! operations wait until the story answers them, calls to the others run
//! through their adapters while the story records them, and a clock the story
//! controls stamps commands and fires scheduled ones. A story fails on any
//! committed event, rejection, external call or saga defect it does not
//! account for, in any order its concurrent policies and saga steps can run.

use crate::domain::{Aggregate, Command, Operation, Ref, Saga, SagaStatus, Services, Signal, View};
use crate::model::Model;
use crate::runtime::{
    Answer, Effects, ExitJson, Inner, RunStatus, Scheduler, Shared, Wiring, block_on, dispatch,
    drive, erase_adapter, new_runtime, undefined,
};
use crate::time::{ClockAt, Timestamp, format_duration, millis};
use crate::value::{
    Erased, brief_message, clip, into_json, partial, short_type_name, show, summarize,
    summarize_all, to_json,
};
use serde_json::Value;
use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::{Future, poll_fn};
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

/// The time a story starts at.
pub(crate) const START: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

/// How far a story got with one step.
#[derive(Clone, Debug, PartialEq)]
pub struct StepReport {
    /// The step's number, from 1.
    pub step: usize,
    /// The step's kind: `Given`, `When`, `Then`, ...
    pub kind: &'static str,
    pub status: StepStatus,
    /// A one-line summary of the step.
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Passed,
    Failed,
    NotRun,
}

/// A failed story expectation. `message` starts with `reason`, then lists
/// every step (✓ passed, ✗ failed, blank: not run) and the events each touched
/// aggregate committed so far.
#[derive(Clone, Debug)]
pub struct StoryFailure {
    /// The step that failed (the last step for a failure at the end of the story).
    pub step: usize,
    pub message: String,
    /// Why the story failed, without the step list.
    pub reason: String,
    pub steps: Vec<StepReport>,
    /// The tags of the events committed so far, per touched aggregate (`Aggregate/id`).
    pub events: Vec<(String, Vec<String>)>,
    /// When the story failed only in another order of its concurrent work:
    /// what ran earlier than it was queued. Empty otherwise.
    pub order: Vec<String>,
}

impl fmt::Display for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for StoryFailure {}

/// A failure inside the runner, before it is turned into a [`StoryFailure`].
#[derive(Default)]
struct StepFailed {
    step: usize,
    message: String,
    /// The failure is about the whole story, not one step.
    at_end: bool,
    expected: Option<String>,
    actual: Option<String>,
    /// What the expected / actual pair is about, e.g. `Counter/c-1`.
    label: Option<String>,
    /// A line to print under the failed step.
    detail: Option<String>,
}

impl StepFailed {
    fn compared(mut self, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self.actual = Some(actual.into());
        self
    }
    fn labelled(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// What `then` takes: an event, or a group of events built by [`any_order`] or [`in_order`].
#[derive(Clone, Debug)]
pub enum Expected<E> {
    Event(E),
    AnyOrder(Vec<Expected<E>>),
    InOrder(Vec<Expected<E>>),
}

impl<E> From<E> for Expected<E> {
    fn from(event: E) -> Self {
        Expected::Event(event)
    }
}

/// These events commit in any order: the same events, with the same payloads
/// and as many of each, consumed once each. A group inside it keeps its own
/// order, and its events may interleave with the others.
pub fn any_order<E, I>(items: I) -> Expected<E>
where
    I: IntoIterator,
    I::Item: Into<Expected<E>>,
{
    Expected::AnyOrder(items.into_iter().map(Into::into).collect())
}

/// These events commit in this order. Inside [`any_order`], the others may
/// commit between them; `then` is already in order at the top.
pub fn in_order<E, I>(items: I) -> Expected<E>
where
    I: IntoIterator,
    I::Item: Into<Expected<E>>,
{
    Expected::InOrder(items.into_iter().map(Into::into).collect())
}

#[derive(Clone)]
enum Group {
    Event(Erased),
    Any(Vec<Group>),
    In(Vec<Group>),
}

fn erase_expected<E: crate::Message>(expected: Expected<E>) -> Group {
    match expected {
        Expected::Event(event) => Group::Event(Erased::of(&event)),
        Expected::AnyOrder(items) => Group::Any(items.into_iter().map(erase_expected).collect()),
        Expected::InOrder(items) => Group::In(items.into_iter().map(erase_expected).collect()),
    }
}

/// One expected event, and the indexes of the events that must commit before it.
struct Leaf {
    event: Erased,
    after: Vec<usize>,
}

/// Flatten expected events and groups into leaves with their precedences: in
/// order, every event of an item comes after every event of the items before it.
fn leaves_of(items: &[Group]) -> Vec<Leaf> {
    fn walk(item: &Group, before: &[usize], leaves: &mut Vec<Leaf>) -> Vec<usize> {
        match item {
            Group::Event(event) => {
                leaves.push(Leaf {
                    event: event.clone(),
                    after: before.to_vec(),
                });
                vec![leaves.len() - 1]
            }
            Group::Any(items) => items
                .iter()
                .flat_map(|child| walk(child, before, leaves))
                .collect(),
            Group::In(items) => {
                let mut last: Option<Vec<usize>> = None;
                for child in items {
                    let own = walk(child, last.as_deref().unwrap_or(before), leaves);
                    // An empty group adds no constraint.
                    if !own.is_empty() {
                        last = Some(own);
                    }
                }
                last.unwrap_or_default()
            }
        }
    }
    let mut leaves = Vec::new();
    walk(&Group::In(items.to_vec()), &[], &mut leaves);
    leaves
}

/// Whether `actual` (events as JSON text) satisfies the leaves: each event
/// matches one leaf whose predecessors already matched. Backtracks over equal leaves.
fn matches_order(leaves: &[Leaf], actual: &[String], ordered: bool) -> bool {
    fn go(
        position: usize,
        leaves: &[Leaf],
        expected: &[String],
        actual: &[String],
        used: &mut Vec<bool>,
        dead: &mut HashSet<Vec<bool>>,
        ordered: bool,
    ) -> bool {
        if position == actual.len() {
            return true;
        }
        if dead.contains(used) {
            return false;
        }
        for i in 0..leaves.len() {
            if used[i] || expected[i] != actual[position] {
                continue;
            }
            if ordered && !leaves[i].after.iter().all(|j| used[*j]) {
                continue;
            }
            used[i] = true;
            if go(position + 1, leaves, expected, actual, used, dead, ordered) {
                return true;
            }
            used[i] = false;
        }
        dead.insert(used.clone());
        false
    }
    if actual.len() != leaves.len() {
        return false;
    }
    let expected: Vec<String> = leaves.iter().map(|leaf| show(&leaf.event.json)).collect();
    go(
        0,
        leaves,
        &expected,
        actual,
        &mut vec![false; leaves.len()],
        &mut HashSet::new(),
        ordered,
    )
}

/// Expected events and groups in a short form: `Opened, any(Recorded, Admitted)`.
fn brief_expected(items: &[Group]) -> String {
    items
        .iter()
        .map(|item| match item {
            Group::Event(event) => event.brief(),
            Group::Any(items) => format!("any({})", brief_expected(items)),
            Group::In(items) => format!("in({})", brief_expected(items)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Expected events and groups as JSON for a failure message.
fn show_expected(items: &[Group]) -> String {
    let inner = |items: &[Group]| {
        let shown = show_expected(items);
        shown[1..shown.len() - 1].to_string()
    };
    let parts: Vec<String> = items
        .iter()
        .map(|item| match item {
            Group::Event(event) => show(&event.json),
            Group::Any(items) => format!("any_order({})", inner(items)),
            Group::In(items) => format!("in_order({})", inner(items)),
        })
        .collect();
    format!("[{}]", parts.join(","))
}

/// The command a `when` is about to send, as [`Scenario::provide_with`] sees it.
#[derive(Clone, Debug)]
pub struct Sent {
    /// The command's tag: its type's name.
    pub command: String,
    /// The command, as JSON.
    pub payload: Value,
    /// The aggregate the command is for, and the id of the instance.
    pub aggregate: &'static str,
    pub id: String,
}

#[derive(Clone)]
struct Stream {
    aggregate: &'static str,
    id: String,
}

impl Stream {
    fn of<A: Aggregate>(instance: &Ref<A>) -> Stream {
        Stream {
            aggregate: A::NAME,
            id: instance.id().to_string(),
        }
    }
    fn name(&self) -> String {
        format!("{}/{}", self.aggregate, self.id)
    }
}

pub(crate) enum Outcome {
    Accepted(Value),
    Rejected(Erased),
}

pub(crate) type SendFn = Rc<dyn Fn(&Shared, &str, &Services) -> Result<Outcome, String>>;

pub(crate) fn sender<C: Command>(command: C) -> SendFn {
    Rc::new(move |rt, command_id, services| {
        dispatch(rt, &command, command_id, services).map(|outcome| match outcome {
            Ok(receipt) => Outcome::Accepted(to_json(&receipt.reply)),
            Err(rejection) => Outcome::Rejected(Erased::of(&rejection)),
        })
    })
}

#[derive(Clone)]
enum Check {
    Partial(Value),
    Holds(Rc<dyn Fn(&dyn Any) -> bool>),
}

#[derive(Clone)]
enum ExpectedStatus {
    NotStarted,
    Running,
    Completed(Value),
    Rejected(Value),
    Died,
}

#[derive(Clone)]
enum Reply {
    Success(Value, Rc<dyn Any>),
    Failure(Value, Rc<dyn Any>),
    Die(String),
}

#[derive(Clone)]
struct Op {
    system: &'static str,
    operation: &'static str,
    tag: Option<String>,
}

impl Op {
    fn of<O: Operation>(tag: Option<&str>) -> Op {
        Op {
            system: O::SYSTEM,
            operation: O::NAME,
            tag: tag.map(str::to_string),
        }
    }
    fn name(&self) -> String {
        format!("{}.{}", self.system, self.operation)
    }
    fn call_name(&self) -> String {
        match &self.tag {
            Some(tag) => format!("\"{tag}\" {}", self.name()),
            None => self.name(),
        }
    }
}

#[derive(Clone)]
enum Step {
    Given {
        stream: Stream,
        events: Vec<Erased>,
    },
    When {
        command: Erased,
        target: Stream,
        send: SendFn,
        undefined: Rc<dyn Fn(&Model) -> Option<String>>,
    },
    Then {
        stream: Stream,
        events: Vec<Group>,
    },
    Rejected {
        rejection: Erased,
    },
    Replied {
        reply: Value,
    },
    State {
        stream: Stream,
        check: Check,
    },
    View {
        view: &'static str,
        key: String,
        check: Option<Check>,
    },
    Call {
        op: Op,
        args: Value,
    },
    Answer {
        op: Op,
        reply: Reply,
    },
    Returned {
        op: Op,
        expected: ExitJson,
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
        value: Value,
    },
    Saga {
        saga: &'static str,
        key: String,
        expected: ExpectedStatus,
    },
    Provide {
        service: &'static str,
        id: TypeId,
        value: Rc<dyn Any>,
    },
    ProvideWith {
        service: &'static str,
        id: TypeId,
        make: Rc<dyn Fn(&Sent) -> Result<Rc<dyn Any>, String>>,
    },
}

impl Step {
    fn kind(&self) -> &'static str {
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
    fn describe(&self) -> String {
        let briefs = |events: &[Erased]| {
            summarize_all(
                &events.iter().map(Erased::brief).collect::<Vec<_>>(),
                "nothing new",
            )
        };
        let checked = |check: &Check| match check {
            Check::Partial(expected) => format!(": {}", summarize(expected)),
            Check::Holds(_) => String::new(),
        };
        match self {
            Step::Given { stream, events } => format!("{}: {}", stream.name(), briefs(events)),
            Step::When { command, .. } => clip(&command.brief(), 80),
            Step::Then { stream, events } => {
                format!(
                    "{}: {}",
                    stream.name(),
                    if events.is_empty() {
                        "nothing new".to_string()
                    } else {
                        clip(&brief_expected(events), 80)
                    }
                )
            }
            Step::Rejected { rejection } => clip(&rejection.brief(), 80),
            Step::Replied { reply } => summarize(reply),
            Step::State { stream, check } => format!("{}{}", stream.name(), checked(check)),
            Step::View { view, key, check } => format!(
                "{view}({key}){}",
                check.as_ref().map_or(": none".to_string(), checked)
            ),
            Step::Call { op, args } => format!("{} {}", op.call_name(), summarize(args)),
            Step::Answer { op, reply } => format!(
                "{} → {}",
                op.call_name(),
                match reply {
                    Reply::Success(value, _) => summarize(value),
                    Reply::Failure(error, _) => format!("fail {}", summarize(error)),
                    Reply::Die(_) => "die".to_string(),
                }
            ),
            Step::Returned { op, expected } => format!(
                "{} → {}",
                op.call_name(),
                match expected {
                    ExitJson::Success(value) => summarize(value),
                    ExitJson::Failure(error) => format!("failed {}", summarize(error)),
                }
            ),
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
            } => format!("{saga} {key:?}: {signal} = {}", summarize(value)),
            Step::Saga {
                saga,
                key,
                expected,
            } => format!(
                "{saga} {key:?}: {}",
                match expected {
                    ExpectedStatus::NotStarted => "NotStarted",
                    ExpectedStatus::Running => "Running",
                    ExpectedStatus::Completed(_) => "Completed",
                    ExpectedStatus::Rejected(_) => "Rejected",
                    ExpectedStatus::Died => "Died",
                }
            ),
            Step::Provide { service, .. } => (*service).to_string(),
            Step::ProvideWith { service, .. } => format!("{service} = (computed at each when)"),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Config {
    pub model: Model,
    pub wiring: Wiring,
}

/// A story runner for a model: which external operations the stories answer
/// themselves, and the adapters of the ones that run for real.
///
/// ```ignore
/// let story = Story::new(bank()).stub::<Score>();
///
/// story
///     .scenario()
///     .given(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 30 })
///     .then(&account, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }])
///     .replied(Balance { balance: 70 })
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 100 })
///     .rejected(WithdrawRejection::InsufficientFunds { balance: 70, requested: 100 })
///     .check();
/// ```
#[derive(Clone)]
pub struct Story {
    pub(crate) config: Rc<Config>,
}

impl Story {
    #[must_use]
    pub fn new(model: Model) -> Story {
        Story {
            config: Rc::new(Config {
                model,
                wiring: Wiring::default(),
            }),
        }
    }

    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub<O: Operation>(mut self) -> Story {
        Rc::make_mut(&mut self.config)
            .wiring
            .stubbed
            .insert((O::SYSTEM, O::NAME));
        self
    }

    /// Run an external operation for real, through this adapter. The story
    /// records each call, and asserts it with `call`, then `returned` or `failed`.
    #[must_use]
    pub fn adapter<O, F, Fut>(mut self, adapter: F) -> Story
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
    {
        Rc::make_mut(&mut self.config)
            .wiring
            .adapters
            .insert(TypeId::of::<O>(), erase_adapter::<O, F, Fut>(adapter));
        self
    }

    /// Start a story: add its steps, then `check` it.
    pub fn scenario(&self) -> Scenario {
        Scenario {
            config: self.config.clone(),
            steps: Vec::new(),
            last: PhantomData,
        }
    }
}

/// The type of a [`Scenario`] whose last `when` sent a `C`: `rejected` and
/// `replied` take only what that command declares.
pub struct After<C>(PhantomData<C>);

/// The steps of a story. Nothing runs until `check`, `outcome` or `run`.
#[must_use = "a scenario does nothing until it is run: end it with .check()"]
pub struct Scenario<Last = ()> {
    config: Rc<Config>,
    steps: Vec<Step>,
    last: PhantomData<Last>,
}

impl<C: Command> Scenario<After<C>> {
    /// The last command was rejected with exactly this rejection.
    pub fn rejected(self, rejection: C::Rejection) -> Self {
        self.step(Step::Rejected {
            rejection: Erased::owned(rejection),
        })
    }

    /// The last command's reply.
    pub fn replied(self, reply: C::Reply) -> Self {
        self.step(Step::Replied {
            reply: into_json(reply),
        })
    }
}

impl<Last> Scenario<Last> {
    fn step<Next>(mut self, step: Step) -> Scenario<Next> {
        self.steps.push(step);
        Scenario {
            config: self.config,
            steps: self.steps,
            last: PhantomData,
        }
    }

    /// History: events already committed on a stream. They reach views, but
    /// never trigger policies.
    pub fn given<A: Aggregate>(
        self,
        instance: &Ref<A>,
        events: impl IntoIterator<Item = A::Event>,
    ) -> Self {
        self.step(Step::Given {
            stream: Stream::of(instance),
            events: events.into_iter().map(|event| Erased::of(&event)).collect(),
        })
    }

    /// Send a command, then run every policy and saga until the model settles.
    pub fn when<C: Command>(self, command: C) -> Scenario<After<C>> {
        let erased = Erased::of(&command);
        let target = Stream {
            aggregate: <C::Aggregate as Aggregate>::NAME,
            id: command.target(),
        };
        self.step(Step::When {
            command: erased,
            target,
            send: sender(command),
            undefined: Rc::new(|model| undefined::<C>(&model.0)),
        })
    }

    /// The next events committed on a stream, since the last `then` or
    /// `given` on it. Events listed one after another must commit in that
    /// order; wrap events whose order the model does not define in [`any_order`].
    pub fn then<A, I>(self, instance: &Ref<A>, events: I) -> Self
    where
        A: Aggregate,
        I: IntoIterator,
        I::Item: Into<Expected<A::Event>>,
    {
        self.step(Step::Then {
            stream: Stream::of(instance),
            events: events
                .into_iter()
                .map(|event| erase_expected(event.into()))
                .collect(),
        })
    }

    /// Nothing new was committed on a stream.
    pub fn then_nothing<A: Aggregate>(self, instance: &Ref<A>) -> Self {
        self.step(Step::Then {
            stream: Stream::of(instance),
            events: Vec::new(),
        })
    }

    /// An aggregate instance's state holds every field of `expected`.
    pub fn state<A: Aggregate>(self, instance: &Ref<A>, expected: Value) -> Self {
        self.step(Step::State {
            stream: Stream::of(instance),
            check: Check::Partial(expected),
        })
    }

    /// An aggregate instance's state passes `holds`.
    pub fn state_is<A: Aggregate>(
        self,
        instance: &Ref<A>,
        holds: impl Fn(&A::State) -> bool + 'static,
    ) -> Self {
        let check = Check::Holds(Rc::new(move |state| {
            state.downcast_ref::<A::State>().is_some_and(&holds)
        }));
        self.step(Step::State {
            stream: Stream::of(instance),
            check,
        })
    }

    /// A view key's state holds every field of `expected`.
    pub fn view<V: View>(self, key: &str, expected: Value) -> Self {
        self.step(Step::View {
            view: V::NAME,
            key: key.to_string(),
            check: Some(Check::Partial(expected)),
        })
    }

    /// A view key's state passes `holds`.
    pub fn view_is<V: View>(self, key: &str, holds: impl Fn(&V::State) -> bool + 'static) -> Self {
        let check = Check::Holds(Rc::new(move |state| {
            state.downcast_ref::<V::State>().is_some_and(&holds)
        }));
        self.step(Step::View {
            view: V::NAME,
            key: key.to_string(),
            check: Some(check),
        })
    }

    /// No event has reached this view key.
    pub fn view_none<V: View>(self, key: &str) -> Self {
        self.step(Step::View {
            view: V::NAME,
            key: key.to_string(),
            check: None,
        })
    }

    /// A call to an external operation was made with these (partial)
    /// arguments. Every call needs one: a stubbed call before it is answered,
    /// a real call before it is asserted. Each call is matched once, earliest first.
    pub fn call<O: Operation>(self, args: Value) -> Self {
        self.step(Step::Call {
            op: Op::of::<O>(None),
            args,
        })
    }

    /// Like [`call`](Self::call), naming the call so a later step can answer or assert exactly it.
    pub fn call_as<O: Operation>(self, tag: &str, args: Value) -> Self {
        self.step(Step::Call {
            op: Op::of::<O>(Some(tag)),
            args,
        })
    }

    fn answer<O: Operation>(self, tag: Option<&str>, reply: Reply) -> Self {
        self.step(Step::Answer {
            op: Op::of::<O>(tag),
            reply,
        })
    }

    /// Answer the only waiting call to a stubbed operation.
    pub fn succeed<O: Operation>(self, value: O::Output) -> Self {
        self.answer::<O>(None, Reply::Success(to_json(&value), Rc::new(value)))
    }

    /// Answer the call a `call_as` step named.
    pub fn succeed_as<O: Operation>(self, tag: &str, value: O::Output) -> Self {
        self.answer::<O>(Some(tag), Reply::Success(to_json(&value), Rc::new(value)))
    }

    /// Fail a waiting call with the operation's declared error, as when the vendor refuses.
    pub fn fail<O: Operation>(self, error: O::Error) -> Self {
        self.answer::<O>(None, Reply::Failure(to_json(&error), Rc::new(error)))
    }

    pub fn fail_as<O: Operation>(self, tag: &str, error: O::Error) -> Self {
        self.answer::<O>(Some(tag), Reply::Failure(to_json(&error), Rc::new(error)))
    }

    /// Fail a waiting call with a defect, as when the transport breaks: the
    /// policy or saga run that made it dies.
    pub fn die<O: Operation>(self, defect: &str) -> Self {
        self.answer::<O>(None, Reply::Die(defect.to_string()))
    }

    pub fn die_as<O: Operation>(self, tag: &str, defect: &str) -> Self {
        self.answer::<O>(Some(tag), Reply::Die(defect.to_string()))
    }

    /// A real call to an operation that is not stubbed returned this value.
    pub fn returned<O: Operation>(self, value: O::Output) -> Self {
        self.step(Step::Returned {
            op: Op::of::<O>(None),
            expected: ExitJson::Success(into_json(value)),
        })
    }

    pub fn returned_as<O: Operation>(self, tag: &str, value: O::Output) -> Self {
        self.step(Step::Returned {
            op: Op::of::<O>(Some(tag)),
            expected: ExitJson::Success(into_json(value)),
        })
    }

    /// A real call to an operation that is not stubbed failed with this error.
    pub fn failed<O: Operation>(self, error: O::Error) -> Self {
        self.step(Step::Returned {
            op: Op::of::<O>(None),
            expected: ExitJson::Failure(into_json(error)),
        })
    }

    pub fn failed_as<O: Operation>(self, tag: &str, error: O::Error) -> Self {
        self.step(Step::Returned {
            op: Op::of::<O>(Some(tag)),
            expected: ExitJson::Failure(into_json(error)),
        })
    }

    /// Move the clock: later commands are stamped with it, and scheduled
    /// commands and saga sleeps that are now due fire. It only moves forward.
    pub fn clock(self, at: impl Into<ClockAt>) -> Self {
        self.step(Step::Clock { at: at.into() })
    }

    /// Move the clock forward by a duration.
    pub fn advance(self, by: Duration) -> Self {
        self.step(Step::Advance { by })
    }

    /// Provide a service to the commands that follow, as their middleware
    /// would (for example the current actor). Replaces an earlier value of its type.
    pub fn provide<T: 'static>(self, service: T) -> Self {
        self.step(Step::Provide {
            service: short_type_name::<T>(),
            id: TypeId::of::<T>(),
            value: Rc::new(service),
        })
    }

    /// Provide a service computed for each command, as a middleware computes
    /// it for each request. If `make` fails, the `when` fails, naming the service.
    pub fn provide_with<T: 'static>(
        self,
        make: impl Fn(&Sent) -> Result<T, String> + 'static,
    ) -> Self {
        self.step(Step::ProvideWith {
            service: short_type_name::<T>(),
            id: TypeId::of::<T>(),
            make: Rc::new(move |sent| make(sent).map(|value| Rc::new(value) as Rc<dyn Any>)),
        })
    }

    /// Start a saga run from outside the model (a policy starts the ones the model's events cause).
    pub fn start<S: Saga>(self, key: &str, input: S::Input) -> Self {
        let run = key.to_string();
        self.step(Step::Start {
            saga: S::NAME,
            key: key.to_string(),
            start: Rc::new(move |rt, services| {
                Effects::new(
                    rt.clone(),
                    services.clone(),
                    &format!("story start {}/{run}", S::NAME),
                    None,
                )
                .start::<S>(run.clone(), input.clone());
            }),
        })
    }

    /// Complete a signal a saga run waits on, then let it run.
    pub fn signal<S: Saga, G: Signal>(self, key: &str, value: G::Value) -> Self {
        self.step(Step::Signal {
            saga: S::NAME,
            key: key.to_string(),
            signal: G::NAME,
            value: into_json(value),
        })
    }

    /// Check where a saga run is. A run that dies fails the story unless a step asserts `Died`.
    pub fn saga<S: Saga>(self, key: &str, expected: SagaStatus<S::Output, S::Rejection>) -> Self {
        let expected = match expected {
            SagaStatus::NotStarted => ExpectedStatus::NotStarted,
            SagaStatus::Running => ExpectedStatus::Running,
            SagaStatus::Completed(result) => ExpectedStatus::Completed(to_json(&result)),
            SagaStatus::Rejected(rejection) => ExpectedStatus::Rejected(to_json(&rejection)),
            SagaStatus::Died => ExpectedStatus::Died,
        };
        self.step(Step::Saga {
            saga: S::NAME,
            key: key.to_string(),
            expected,
        })
    }

    /// Run the story, once per order of its concurrent work that can matter.
    /// Await it on any executor when an adapter does real I/O.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story.
    pub async fn run(self) -> Result<(), StoryFailure> {
        explore(&self.config, &self.steps).await
    }

    /// Run the story on this thread: how it failed, if it did.
    ///
    /// # Errors
    /// The first expectation that does not hold, with the whole story.
    pub fn outcome(self) -> Result<(), StoryFailure> {
        block_on(self.run())
    }

    /// Run the story on this thread, and panic with the report if it fails.
    ///
    /// # Panics
    /// When an expectation does not hold.
    #[track_caller]
    pub fn check(self) {
        if let Err(failure) = self.outcome() {
            panic!("\n{failure}\n");
        }
    }
}

/// A choice the runtime asked for: the writers that were ready, and the one that ran.
struct Choice {
    ready: Vec<String>,
    chosen: String,
    /// Writers already tried first here, and those still to try.
    done: Vec<String>,
    todo: Vec<String>,
}

struct Explorer {
    path: Vec<Choice>,
    depth: usize,
    wrote: HashMap<String, Vec<String>>,
}

impl Scheduler for Explorer {
    fn choose(&mut self, ready: &[String]) -> usize {
        let known = self.path.get(self.depth);
        let index = known
            .and_then(|known| ready.iter().position(|label| *label == known.chosen))
            .unwrap_or(0);
        if known.is_none_or(|known| known.ready != ready) {
            // A different queue than the replayed prefix had: start a fresh choice here.
            self.path.truncate(self.depth);
            self.path.push(Choice {
                ready: ready.to_vec(),
                chosen: ready[index].clone(),
                done: vec![ready[index].clone()],
                todo: Vec::new(),
            });
        }
        self.depth += 1;
        index
    }

    fn ran(&mut self, label: &str, touched: &[String]) {
        let wrote = self.wrote.entry(label.to_string()).or_default();
        for stream in touched {
            if !wrote.contains(stream) {
                wrote.push(stream.clone());
            }
        }
    }
}

/// Run a story once per order of its concurrent work that can matter: when
/// several writers (policy deliveries, saga runs and the commands they send)
/// are ready at once, a writer is also tried first when it touched a stream
/// that a writer let ahead of it also touched. Writers on different streams
/// commute, so one order covers them. Depth first, replaying the story from a
/// fresh runtime each time. Every run must pass.
async fn explore(config: &Config, steps: &[Step]) -> Result<(), StoryFailure> {
    let mut path: Vec<Choice> = Vec::new();
    let mut order = 1;
    loop {
        let explorer = RefCell::new(Explorer {
            path,
            depth: 0,
            wrote: HashMap::new(),
        });
        let result = run_once(config, steps, &explorer).await;
        let Explorer {
            path: ran,
            depth,
            wrote,
        } = explorer.into_inner();
        path = ran;
        path.truncate(depth);
        if let Err(failure) = result {
            let swaps: Vec<String> = path
                .iter()
                .filter(|c| c.chosen != c.ready[0])
                .map(|c| format!("{} ran before {}", c.chosen, c.ready[0]))
                .collect();
            if swaps.is_empty() {
                return Err(failure);
            }
            let head = format!("in another order of concurrent work: {}", swaps.join("; "));
            return Err(StoryFailure {
                message: format!(
                    "{}\n  {head}{}",
                    failure.reason,
                    &failure.message[failure.reason.len()..]
                ),
                reason: format!("{}\n  {head}", failure.reason),
                order: swaps,
                ..failure
            });
        }
        // A writer let wait behind one that touched the same stream is tried first there.
        let conflicts = |a: &str, b: &str| {
            let left = wrote.get(a).map_or(&[][..], Vec::as_slice);
            wrote
                .get(b)
                .is_some_and(|right| right.iter().any(|stream| left.contains(stream)))
        };
        for choice in &mut path {
            for other in &choice.ready {
                if !choice.done.contains(other)
                    && !choice.todo.contains(other)
                    && conflicts(&choice.chosen, other)
                {
                    choice.todo.push(other.clone());
                }
            }
        }
        let Some(last) = path.iter().rposition(|choice| !choice.todo.is_empty()) else {
            return Ok(());
        };
        if order >= MAX_ORDERS {
            let reason = format!(
                "the story has more than {MAX_ORDERS} orders of concurrent work that commit to the same streams; split it into smaller stories"
            );
            return Err(StoryFailure {
                step: steps.len(),
                message: reason.clone(),
                reason,
                steps: steps
                    .iter()
                    .enumerate()
                    .map(|(index, step)| StepReport {
                        step: index + 1,
                        kind: step.kind(),
                        status: StepStatus::Passed,
                        summary: step.describe(),
                    })
                    .collect(),
                events: Vec::new(),
                order: Vec::new(),
            });
        }
        order += 1;
        path.truncate(last + 1);
        let choice = &mut path[last];
        let next = choice.todo.remove(0);
        choice.done.push(next.clone());
        choice.chosen = next;
    }
}

async fn settle(
    rt: &Shared,
    scheduler: &RefCell<dyn Scheduler + '_>,
    step: usize,
) -> Result<(), StepFailed> {
    poll_fn(|cx| drive(rt, scheduler, cx))
        .await
        .map_err(|message| StepFailed {
            step,
            message,
            ..Default::default()
        })
}

fn status_json(status: &ExpectedStatus) -> Value {
    use serde_json::json;
    match status {
        ExpectedStatus::NotStarted => json!({"_tag": "NotStarted"}),
        ExpectedStatus::Running => json!({"_tag": "Running"}),
        ExpectedStatus::Completed(result) => json!({"_tag": "Completed", "result": result}),
        ExpectedStatus::Rejected(rejection) => json!({"_tag": "Rejected", "rejection": rejection}),
        ExpectedStatus::Died => json!({"_tag": "Died"}),
    }
}

fn exit_json(exit: &ExitJson) -> Value {
    use serde_json::json;
    match exit {
        ExitJson::Success(value) => json!({"_tag": "Success", "value": value}),
        ExitJson::Failure(error) => json!({"_tag": "Failure", "error": error}),
    }
}

fn state_json(inner: &Inner, stream: &Stream) -> Option<(Value, Box<dyn Any>)> {
    let def = inner.model.aggregate(stream.aggregate)?;
    let state = match inner.stream(&stream.name()) {
        Some(data) => (def.clone_state)(data.state.as_ref()),
        None => (def.initial)(),
    };
    Some(((def.state_json)(state.as_ref()), state))
}

struct Committed {
    tag: String,
    json: Value,
    command_id: String,
}

fn committed(inner: &Inner, stream: &str) -> Vec<Committed> {
    inner.stream(stream).map_or_else(Vec::new, |data| {
        data.events
            .iter()
            .map(|event| Committed {
                tag: event.tag.clone(),
                json: event.json.clone(),
                command_id: event.command_id.clone(),
            })
            .collect()
    })
}

fn show_all(values: impl IntoIterator<Item = Value>) -> String {
    show(&Value::Array(values.into_iter().collect()))
}

async fn run_once(
    config: &Config,
    steps: &[Step],
    scheduler: &RefCell<dyn Scheduler + '_>,
) -> Result<(), StoryFailure> {
    let rt = new_runtime(
        config.model.0.clone(),
        Rc::new(config.wiring.clone()),
        START,
    );
    // The aggregates the story touched, for the report's "events so far".
    let mut touched: Vec<String> = Vec::new();
    let result = run_steps(&rt, config, steps, scheduler, &mut touched).await;
    result.map_err(|failure| report(failure, steps, &rt.borrow(), &touched))
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per kind of step, over the state the steps share: split up, each arm would take that state as arguments"
)]
async fn run_steps(
    rt: &Shared,
    config: &Config,
    steps: &[Step],
    scheduler: &RefCell<dyn Scheduler + '_>,
    touched: &mut Vec<String>,
) -> Result<(), StepFailed> {
    enum Last {
        Accepted(Value),
        Rejected(Erased),
    }
    let mut cursors: HashMap<String, usize> = HashMap::new();
    // The step that committed each event, in the order of the runtime's commits.
    let mut committed_at: Vec<usize> = Vec::new();
    let mut last: Option<Last> = None;
    let mut unasserted: Option<(usize, Erased)> = None;
    let mut provided = Services::default();
    // What `provide_with` computes at each `when`, by the service's type.
    let mut computed: Vec<(
        TypeId,
        &'static str,
        Rc<dyn Fn(&Sent) -> Result<Rc<dyn Any>, String>>,
    )> = Vec::new();
    let mut asserted_deaths: HashSet<(String, String)> = HashSet::new();
    let stubbed = |op: &Op| config.wiring.stubbed.contains(&(op.system, op.operation));
    let not_asserted = |(step, rejection): &(usize, Erased)| StepFailed {
        step: *step,
        message: format!(
            "the command was rejected with {}, which no step asserts",
            rejection.tag
        ),
        detail: Some(format!("rejected {}", clip(&rejection.brief(), 80))),
        ..Default::default()
    };
    let mut touch = |name: String| {
        if !touched.contains(&name) {
            touched.push(name);
        }
    };

    for (index, s) in steps.iter().enumerate() {
        let step = index + 1;
        {
            let commits = rt.borrow().commits.len();
            committed_at.resize(commits, index);
        }
        let fail = |message: String| StepFailed {
            step,
            message: format!("{}: {message}", s.kind()),
            ..Default::default()
        };
        if let Some(rejected) = &unasserted
            && !matches!(s, Step::Rejected { .. })
        {
            return Err(not_asserted(rejected));
        }
        match s {
            Step::Clock { at } => {
                let at = match at {
                    ClockAt::At(at) => at.0,
                    ClockAt::Invalid(text) => return Err(fail(format!("{text} is not a time"))),
                };
                // Once a step has run at the current time, the clock only moves forward.
                let started = steps[..index].iter().any(|earlier| {
                    !matches!(earlier, Step::Provide { .. } | Step::ProvideWith { .. })
                });
                let now = rt.borrow().now;
                if started && at < now {
                    let (now, at) = (Timestamp(now).to_iso(), Timestamp(at).to_iso());
                    return Err(
                        fail(format!("the clock cannot move back, from {now} to {at}"))
                            .compared(format!("{now} or later"), at),
                    );
                }
                rt.borrow_mut().now = at;
                // Scheduled commands that are now due fire, and their policies run.
                settle(rt, scheduler, step).await?;
            }
            Step::Advance { by } => {
                {
                    let mut inner = rt.borrow_mut();
                    inner.now = inner.now.saturating_add(millis(*by));
                }
                settle(rt, scheduler, step).await?;
            }
            Step::Provide { id, value, .. } => {
                computed.retain(|(other, _, _)| other != id);
                provided.insert(*id, value.clone());
            }
            Step::ProvideWith { service, id, make } => {
                computed.retain(|(other, _, _)| other != id);
                computed.push((*id, service, make.clone()));
                provided.remove(*id);
            }
            Step::Given { stream, events } => {
                touch(stream.name());
                if config.model.0.aggregate(stream.aggregate).is_none() {
                    return Err(fail(format!(
                        "the model {} has no aggregate {}",
                        config.model.0.name, stream.aggregate
                    )));
                }
                let length = {
                    let mut inner = rt.borrow_mut();
                    inner.commit(stream.aggregate, &stream.id, events, "given", false);
                    inner
                        .stream(&stream.name())
                        .map_or(0, |data| data.events.len())
                };
                cursors.insert(stream.name(), length);
                settle(rt, scheduler, step).await?;
            }
            Step::When {
                command,
                target,
                send,
                undefined,
            } => {
                touch(target.name());
                if let Some(problem) = undefined(&config.model) {
                    return Err(fail(problem));
                }
                let mut services = provided.clone();
                for (id, service, make) in &computed {
                    let sent = Sent {
                        command: command.tag.clone(),
                        payload: command.json.clone(),
                        aggregate: target.aggregate,
                        id: target.id.clone(),
                    };
                    match make(&sent) {
                        Ok(value) => services.insert(*id, value),
                        Err(error) => {
                            return Err(fail(format!("{service} could not be provided: {error}")));
                        }
                    }
                }
                match send(rt, &format!("story:{step}"), &services).map_err(fail)? {
                    Outcome::Accepted(reply) => last = Some(Last::Accepted(reply)),
                    Outcome::Rejected(rejection) => {
                        unasserted = Some((step, rejection.clone()));
                        last = Some(Last::Rejected(rejection));
                    }
                }
                settle(rt, scheduler, step).await?;
            }
            Step::Then {
                stream,
                events: expected,
            } => {
                let name = stream.name();
                touch(name.clone());
                let events = committed(&rt.borrow(), &name);
                let from = cursors.get(&name).copied().unwrap_or(0).min(events.len());
                let leaves = leaves_of(expected);
                let rest = &events[from..];
                let got: Vec<String> = rest
                    .iter()
                    .map(|event| brief_message(&event.tag, &event.json))
                    .collect();
                let shown_expected = if expected.is_empty() {
                    "nothing new".to_string()
                } else {
                    clip(&brief_expected(expected), 80)
                };
                let shown_actual = summarize_all(&got, "nothing new");
                let got_json = show_all(rest.iter().map(|event| event.json.clone()));
                if expected.is_empty() {
                    if !rest.is_empty() {
                        return Err(fail(format!(
                            "expected no new events on {name}, got {got_json}"
                        ))
                        .compared(shown_expected, shown_actual)
                        .labelled(name));
                    }
                    continue;
                }
                if leaves.is_empty() {
                    return Err(fail("expected events, got only empty any_order/in_order groups; assert nothing new with then_nothing(ref)".to_string()));
                }
                let window = &rest[..leaves.len().min(rest.len())];
                let actual: Vec<String> = window.iter().map(|event| show(&event.json)).collect();
                if !matches_order(&leaves, &actual, true) {
                    // The right events in an order the step rules out: say so when
                    // different commands wrote them in one step, as concurrent
                    // reactions (policies, saga steps) do.
                    let writers: HashSet<&str> = window
                        .iter()
                        .map(|event| event.command_id.as_str())
                        .collect();
                    let written_in: HashSet<usize> = {
                        let inner = rt.borrow();
                        let at = inner.stream_at(&name);
                        (0..window.len())
                            .map(|i| {
                                inner
                                    .commits
                                    .iter()
                                    .position(|commit| Some(commit.0) == at && commit.1 == from + i)
                                    .and_then(|c| committed_at.get(c))
                                    .copied()
                                    .unwrap_or(step)
                            })
                            .collect()
                    };
                    let reordered = matches_order(&leaves, &actual, false)
                        && writers.len() > 1
                        && written_in.len() == 1;
                    let hint = if reordered {
                        format!(
                            "\n  The same events, in another order. {} different commands wrote them in step {}; if the model does not order them, wrap them in any_order(...)",
                            writers.len(),
                            written_in.iter().next().copied().unwrap_or(step)
                        )
                    } else {
                        String::new()
                    };
                    return Err(StepFailed {
                        step,
                        message: format!(
                            "Then: on {name}\n  expected {}\n  actual   {got_json}{hint}",
                            show_expected(expected)
                        ),
                        ..Default::default()
                    }
                    .compared(shown_expected, shown_actual)
                    .labelled(name));
                }
                cursors.insert(name, from + leaves.len());
            }
            Step::Rejected { rejection } => {
                let actual = match &last {
                    Some(Last::Rejected(actual)) => actual,
                    Some(Last::Accepted(reply)) => {
                        return Err(fail(
                            "expected a rejection, the command was accepted".to_string(),
                        )
                        .compared(
                            clip(&rejection.brief(), 80),
                            format!("accepted {}", summarize(reply)),
                        ));
                    }
                    None => {
                        return Err(fail(
                            "expected a rejection, the command was never sent".to_string(),
                        )
                        .compared(clip(&rejection.brief(), 80), "never sent"));
                    }
                };
                if actual.json != rejection.json {
                    return Err(fail(format!(
                        "expected {}, got {}",
                        show(&rejection.json),
                        show(&actual.json)
                    ))
                    .compared(clip(&rejection.brief(), 80), clip(&actual.brief(), 80)));
                }
                unasserted = None;
            }
            Step::Replied { reply } => {
                let Some(Last::Accepted(actual)) = &last else {
                    return Err(fail("the last command was not accepted".to_string()));
                };
                if actual != reply {
                    return Err(
                        fail(format!("expected {}, got {}", show(reply), show(actual)))
                            .compared(summarize(reply), summarize(actual)),
                    );
                }
            }
            Step::State { stream, check } => {
                let name = stream.name();
                touch(name.clone());
                let Some((json, state)) = state_json(&rt.borrow(), stream) else {
                    return Err(fail(format!(
                        "the model {} has no aggregate {}",
                        config.model.0.name, stream.aggregate
                    )));
                };
                match check {
                    Check::Holds(holds) => {
                        if !holds(state.as_ref()) {
                            return Err(fail(format!(
                                "{name} does not pass the check\n  actual   {}",
                                show(&json)
                            ))
                            .compared("a state that passes the check", summarize(&json))
                            .labelled(name));
                        }
                    }
                    Check::Partial(expected) => {
                        if !partial(expected, &json) {
                            return Err(fail(format!(
                                "{name}\n  expected {}\n  actual   {}",
                                show(expected),
                                show(&json)
                            ))
                            .compared(summarize(expected), summarize(&json))
                            .labelled(name));
                        }
                    }
                }
            }
            Step::View { view, key, check } => {
                let label = format!("{view}({key})");
                let Some(def) = config.model.0.view(view) else {
                    return Err(fail(format!(
                        "{view} is not a view of the model {}",
                        config.model.0.name
                    )));
                };
                let inner = rt.borrow();
                let current = inner.views.get(&(*view, key.clone()));
                let json = current.map(|state| (def.state_json)(state.as_ref()));
                match (check, current, json) {
                    (None, None, _) => {}
                    (None, Some(_), Some(json)) => {
                        return Err(fail(format!(
                            "expected {label} to not exist, got {}",
                            show(&json)
                        ))
                        .compared("none", summarize(&json))
                        .labelled(label));
                    }
                    (Some(check), Some(state), Some(json)) => match check {
                        Check::Holds(holds) => {
                            if !holds(state.as_ref()) {
                                return Err(fail(format!(
                                    "{label} does not pass the check\n  actual   {}",
                                    show(&json)
                                ))
                                .compared("a state that passes the check", summarize(&json))
                                .labelled(label));
                            }
                        }
                        Check::Partial(expected) => {
                            if !partial(expected, &json) {
                                return Err(fail(format!(
                                    "{label}\n  expected {}\n  actual   {}",
                                    show(expected),
                                    show(&json)
                                ))
                                .compared(summarize(expected), summarize(&json))
                                .labelled(label));
                            }
                        }
                    },
                    (Some(check), _, _) => {
                        let expected = match check {
                            Check::Partial(expected) => summarize(expected),
                            Check::Holds(_) => "a state".to_string(),
                        };
                        return Err(fail(format!("{label} does not exist"))
                            .compared(expected, "none")
                            .labelled(label));
                    }
                    (None, Some(_), None) => unreachable!("a view's state has a JSON form"),
                }
            }
            Step::Call { op, args } => {
                let name = op.name();
                let mut inner = rt.borrow_mut();
                if let Some(tag) = &op.tag {
                    if inner
                        .observed
                        .iter()
                        .any(|call| call.tag.as_ref() == Some(tag))
                    {
                        return Err(fail(format!("\"{tag}\" already names a call")));
                    }
                    if inner
                        .calls
                        .iter()
                        .any(|call| call.tag.as_ref() == Some(tag))
                    {
                        return Err(fail(format!("\"{tag}\" already names a pending call")));
                    }
                }
                if !stubbed(op) {
                    // Each real call is matched once, in the order calls were made.
                    let found = inner.observed.iter_mut().find(|call| {
                        call.system == op.system
                            && call.op == op.operation
                            && !call.expected
                            && partial(args, &call.args)
                    });
                    if let Some(call) = found {
                        call.expected = true;
                        call.tag.clone_from(&op.tag);
                    } else {
                        let made = show_all(
                            inner
                                .observed
                                .iter()
                                .filter(|call| call.system == op.system && call.op == op.operation)
                                .map(|call| call.args.clone()),
                        );
                        return Err(fail(format!(
                            "no unmatched call to {name} matches {}; made: {made}",
                            show(args)
                        )));
                    }
                    continue;
                }
                // Calls are kept in the order they were made: each is matched once, earliest first.
                let found = inner.calls.iter_mut().find(|call| {
                    call.system == op.system
                        && call.op == op.operation
                        && !call.expected
                        && partial(args, &call.args)
                });
                if let Some(call) = found {
                    call.expected = true;
                    if op.tag.is_some() {
                        call.tag.clone_from(&op.tag);
                    }
                } else {
                    let pending = show_all(
                        inner
                            .calls
                            .iter()
                            .filter(|call| call.system == op.system && call.op == op.operation)
                            .map(|call| call.args.clone()),
                    );
                    return Err(fail(format!(
                        "no unmatched pending call to {name} matches {}; pending: {pending}",
                        show(args)
                    )));
                }
            }
            Step::Answer { op, reply } => {
                let name = op.name();
                if !stubbed(op) {
                    return Err(fail(format!(
                        "{name} is not stubbed, so its calls run for real; assert how one ended with returned or failed"
                    )));
                }
                {
                    let mut inner = rt.borrow_mut();
                    let at = if let Some(tag) = &op.tag {
                        let Some(at) = inner
                            .calls
                            .iter()
                            .position(|call| call.tag.as_ref() == Some(tag))
                        else {
                            let tags: Vec<String> = inner
                                .calls
                                .iter()
                                .filter_map(|call| {
                                    call.tag.as_ref().map(|tag| format!("\"{tag}\""))
                                })
                                .collect();
                            return Err(fail(format!(
                                "no pending call is named \"{tag}\"; named: {}",
                                if tags.is_empty() {
                                    "none".to_string()
                                } else {
                                    tags.join(", ")
                                }
                            )));
                        };
                        let call = &inner.calls[at];
                        if call.system != op.system || call.op != op.operation {
                            return Err(fail(format!(
                                "\"{tag}\" names a call to {}.{}, not {name}",
                                call.system, call.op
                            )));
                        }
                        at
                    } else {
                        let pending: Vec<usize> = inner
                            .calls
                            .iter()
                            .enumerate()
                            .filter(|(_, call)| call.system == op.system && call.op == op.operation)
                            .map(|(at, _)| at)
                            .collect();
                        match pending.len() {
                            0 => return Err(fail(format!("no pending call to {name}"))),
                            1 => pending[0],
                            n => {
                                return Err(fail(format!(
                                    "{n} pending calls to {name}; name each with call_as(\"<tag>\", ...) and answer it by tag"
                                )));
                            }
                        }
                    };
                    if !inner.calls[at].expected {
                        return Err(fail(format!(
                            "{name}({}) is answered before a call step checks its arguments",
                            show(&inner.calls[at].args)
                        )));
                    }
                    let call = inner.calls.remove(at);
                    *call.slot.borrow_mut() = Some(match reply {
                        Reply::Success(_, value) => Answer::Success(value.clone()),
                        Reply::Failure(_, error) => Answer::Failure(error.clone()),
                        Reply::Die(defect) => Answer::Die(defect.clone()),
                    });
                    inner.wake(call.task);
                }
                settle(rt, scheduler, step).await?;
            }
            Step::Returned { op, expected } => {
                let name = op.name();
                if stubbed(op) {
                    return Err(fail(format!(
                        "{name} is stubbed; answer its calls with succeed, fail or die"
                    )));
                }
                let mut inner = rt.borrow_mut();
                let at = if let Some(tag) = &op.tag {
                    let Some(at) = inner
                        .observed
                        .iter()
                        .position(|call| call.tag.as_ref() == Some(tag))
                    else {
                        return Err(fail(format!("no call is named \"{tag}\"")));
                    };
                    let call = &inner.observed[at];
                    if call.system != op.system || call.op != op.operation {
                        return Err(fail(format!(
                            "\"{tag}\" names a call to {}.{}, not {name}",
                            call.system, call.op
                        )));
                    }
                    at
                } else {
                    let made: Vec<usize> = inner
                        .observed
                        .iter()
                        .enumerate()
                        .filter(|(_, call)| call.system == op.system && call.op == op.operation)
                        .map(|(at, _)| at)
                        .collect();
                    match made.len() {
                        0 => return Err(fail(format!("no unasserted call to {name}"))),
                        1 => made[0],
                        n => {
                            return Err(fail(format!(
                                "{n} unasserted calls to {name}; name each with call_as(\"<tag>\", ...) and assert it by tag"
                            )));
                        }
                    }
                };
                let call = &inner.observed[at];
                if !call.expected {
                    return Err(fail(format!(
                        "{name}({}) is asserted before a call step checks its arguments",
                        show(&call.args)
                    )));
                }
                let Some(actual) = &call.exit else {
                    return Err(fail(format!("{name}({}) has not ended", show(&call.args))));
                };
                if actual != expected {
                    return Err(fail(format!(
                        "{name}({})\n  expected {}\n  actual   {}",
                        show(&call.args),
                        show(&exit_json(expected)),
                        show(&exit_json(actual))
                    )));
                }
                inner.observed.remove(at);
            }
            Step::Start { saga, start, .. } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                start(rt, &provided);
                settle(rt, scheduler, step).await?;
            }
            Step::Signal {
                saga,
                key,
                signal,
                value,
            } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                rt.borrow_mut().signal(saga, key, signal, value.clone());
                settle(rt, scheduler, step).await?;
            }
            Step::Saga {
                saga,
                key,
                expected,
            } => {
                if config.model.0.saga(saga).is_none() {
                    return Err(fail(format!(
                        "{saga} is not a saga of the model {}",
                        config.model.0.name
                    )));
                }
                let run = ((*saga).to_string(), key.clone());
                let (actual, shown) = match rt.borrow().sagas.get(&run) {
                    None => (ExpectedStatus::NotStarted, None),
                    Some(RunStatus::Running) => (ExpectedStatus::Running, None),
                    Some(RunStatus::Completed(result)) => {
                        (ExpectedStatus::Completed(result.clone()), None)
                    }
                    Some(RunStatus::Rejected(rejection)) => {
                        (ExpectedStatus::Rejected(rejection.clone()), None)
                    }
                    Some(RunStatus::Died(defect)) => (
                        ExpectedStatus::Died,
                        Some(serde_json::json!({"_tag": "Died", "defect": defect})),
                    ),
                };
                if status_json(&actual) != status_json(expected) {
                    return Err(fail(format!(
                        "{saga}\n  expected {}\n  actual   {}",
                        show(&status_json(expected)),
                        show(&shown.unwrap_or_else(|| status_json(&actual)))
                    )));
                }
                if matches!(actual, ExpectedStatus::Died) {
                    asserted_deaths.insert(run);
                }
            }
        }
    }

    if let Some(rejected) = &unasserted {
        return Err(not_asserted(rejected));
    }
    let inner = rt.borrow();
    let at_end = |message: String| StepFailed {
        step: steps.len(),
        at_end: true,
        message,
        ..Default::default()
    };
    if let Some(death) = inner
        .deaths
        .iter()
        .find(|death| !asserted_deaths.contains(&(death.saga.clone(), death.key.clone())))
    {
        return Err(at_end(format!(
            "saga {} run {} died with {}, which no step asserts",
            death.saga, death.key, death.defect
        )));
    }
    let calls = |shown: Vec<String>| {
        show(&Value::Array(
            shown.into_iter().map(Value::String).collect(),
        ))
    };
    if !inner.observed.is_empty() {
        let shown = inner
            .observed
            .iter()
            .map(|call| format!("{}.{}({})", call.system, call.op, show(&call.args)))
            .collect();
        return Err(at_end(format!(
            "real external system calls no step asserts (use call, then returned or failed): {}",
            calls(shown)
        )));
    }
    if !inner.calls.is_empty() {
        let shown = inner
            .calls
            .iter()
            .map(|call| format!("{}.{}({})", call.system, call.op, show(&call.args)))
            .collect();
        return Err(at_end(format!(
            "unanswered external system calls at the end of the story: {}",
            calls(shown)
        )));
    }
    committed_at.resize(inner.commits.len(), steps.len());
    // Every committed event past its stream's cursor is one no `then` asserts.
    let mut loose: Vec<String> = Vec::new();
    for (at, stream) in inner.streams.iter().enumerate() {
        let name = format!("{}/{}", stream.aggregate, stream.id);
        let from = cursors.get(&name).copied().unwrap_or(0);
        if stream.events.len() <= from {
            continue;
        }
        touch(name.clone());
        let rest: Vec<String> = stream.events[from..]
            .iter()
            .map(|event| brief_message(&event.tag, &event.json))
            .collect();
        let first = inner
            .commits
            .iter()
            .position(|commit| *commit == (at, from))
            .and_then(|c| committed_at.get(c));
        loose.push(format!(
            "{name}: {}{}",
            summarize_all(&rest, "nothing new"),
            first.map_or(String::new(), |step| format!(" (from step {step})"))
        ));
    }
    if !loose.is_empty() {
        return Err(StepFailed {
            detail: Some(loose.join("\n")),
            ..at_end(format!(
                "committed events no step asserts (assert them with then): {}",
                loose.join("; ")
            ))
        });
    }
    Ok(())
}

/// Turn a failed step into a failure that shows the whole story.
fn report(failure: StepFailed, steps: &[Step], inner: &Inner, touched: &[String]) -> StoryFailure {
    let events: Vec<(String, Vec<String>)> = touched
        .iter()
        .map(|name| {
            (
                name.clone(),
                inner.stream(name).map_or_else(Vec::new, |data| {
                    data.events.iter().map(|event| event.tag.clone()).collect()
                }),
            )
        })
        .collect();
    let reports: Vec<StepReport> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| StepReport {
            step: index + 1,
            kind: step.kind(),
            status: if index + 1 < failure.step || (failure.at_end && index + 1 == failure.step) {
                StepStatus::Passed
            } else if index + 1 == failure.step {
                StepStatus::Failed
            } else {
                StepStatus::NotRun
            },
            summary: step.describe(),
        })
        .collect();
    StoryFailure {
        step: failure.step,
        order: Vec::new(),
        message: format!(
            "{}\n\n{}",
            failure.message,
            render_report(&failure, &reports, &events)
        ),
        reason: failure.message,
        steps: reports,
        events,
    }
}

/// The story, step by step, with the failed step marked: the tail of a failure message.
fn render_report(
    failure: &StepFailed,
    steps: &[StepReport],
    events: &[(String, Vec<String>)],
) -> String {
    let width = steps.len().to_string().len();
    let mut lines: Vec<String> = Vec::new();
    for s in steps {
        let mark = match s.status {
            StepStatus::Passed => "✓",
            StepStatus::Failed => "✗",
            StepStatus::NotRun => " ",
        };
        let head = format!("  {mark} {:>width$} {:<10} ", s.step, s.kind);
        let indent = " ".repeat(head.chars().count());
        if s.status != StepStatus::Failed {
            lines.push(format!("{head}{}", s.summary).trim_end().to_string());
            continue;
        }
        if let (Some(expected), Some(actual)) = (&failure.expected, &failure.actual) {
            // `Ref: expected X` / `     got      Y`, with the ref (if any) kept in front.
            let label = failure
                .label
                .as_ref()
                .map_or(String::new(), |label| format!("{label}: "));
            lines.push(format!("{head}{label}expected {expected}"));
            lines.push(format!(
                "{indent}{}got      {actual}",
                " ".repeat(label.chars().count())
            ));
        } else {
            lines.push(format!("{head}{}", s.summary).trim_end().to_string());
        }
        if let Some(detail) = &failure.detail {
            lines.push(format!("{indent}{detail}"));
        }
    }
    if failure.at_end {
        let head = format!("  ✗ {} {:<10} ", " ".repeat(width), "end");
        let mut detail = failure.detail.as_deref().unwrap_or("").lines();
        match detail.next() {
            Some(first) => lines.push(format!("{head}{first}")),
            None => lines.push(head.trim_end().to_string()),
        }
        for line in detail {
            lines.push(format!("{}{line}", " ".repeat(head.chars().count())));
        }
    }
    lines.push("  events so far".to_string());
    if events.is_empty() {
        lines.push("    nothing".to_string());
    }
    for (stream, tags) in events {
        lines.push(format!(
            "    {stream}: {}",
            if tags.is_empty() {
                "nothing".to_string()
            } else {
                clip(&tags.join(" → "), 120)
            }
        ));
    }
    lines.join("\n")
}

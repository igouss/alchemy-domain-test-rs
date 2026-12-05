use crate::domain::{Aggregate, Command, Operation, Ref, Saga, SagaStatus, Signal, View};
use crate::model::saga_status;
use crate::runtime::{Answer, AnyStream, Effects, RunStatus, block_on};
use crate::time::ClockAt;
use crate::value::{short_type_name, summarize_all};
use std::any::{Any, TypeId};
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

use super::{Check, Config, Expected, Op, Sent, Step, StoryFailure, StreamId, Then, explore};

/// The type of a [`Scenario`] whose last `when` sent a `C`: `rejected` and
/// `replied` take only what that command declares.
pub struct After<C>(PhantomData<C>);

/// The steps of a story. Nothing runs until `check`, `outcome` or `run`.
#[must_use = "a scenario does nothing until it is run: end it with .check()"]
pub struct Scenario<Last = ()> {
    pub(super) config: Rc<Config>,
    pub(super) steps: Vec<Step>,
    pub(super) last: PhantomData<Last>,
}

impl<C: Command> Scenario<After<C>> {
    /// The last command was rejected with exactly this rejection.
    pub fn rejected(self, rejection: C::Rejection) -> Self {
        self.step(Step::Rejected {
            rejection: Rc::new(rejection),
        })
    }

    /// The last command's reply.
    pub fn replied(self, reply: C::Reply) -> Self {
        self.step(Step::Replied {
            reply: Rc::new(reply),
        })
    }
}

impl<Last> Scenario<Last> {
    pub(super) fn step<Next>(mut self, step: Step) -> Scenario<Next> {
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
        let events: Vec<A::Event> = events.into_iter().collect();
        let shown: Vec<String> = events.iter().map(|event| format!("{event:?}")).collect();
        let instance = instance.clone();
        self.step(Step::Given {
            stream: StreamId::of(&instance),
            shown: summarize_all(&shown, "nothing new"),
            commit: Rc::new(move |inner| {
                inner.commit::<A>(instance.id(), events.clone(), "given", false);
                inner.stream(&instance.stream()).map_or(0, AnyStream::len)
            }),
        })
    }

    /// Send a command, then run every policy and saga until the model settles.
    pub fn when<C: Command>(self, command: C) -> Scenario<After<C>> {
        self.step(Step::When {
            command: Rc::new(command),
        })
    }

    /// The next events committed on a stream, since the last `then` or
    /// `given` on it. Events listed one after another must commit in that
    /// order; wrap events whose order the model does not define in [`any_order`](super::any_order).
    pub fn then<A, I>(self, instance: &Ref<A>, events: I) -> Self
    where
        A: Aggregate,
        I: IntoIterator,
        I::Item: Into<Expected<A::Event>>,
    {
        self.step(Step::Then {
            stream: StreamId::of(instance),
            events: Rc::new(Then::<A>(events.into_iter().map(Into::into).collect())),
        })
    }

    /// Nothing new was committed on a stream.
    pub fn then_nothing<A: Aggregate>(self, instance: &Ref<A>) -> Self {
        self.step(Step::Then {
            stream: StreamId::of(instance),
            events: Rc::new(Then::<A>(Vec::new())),
        })
    }

    /// An aggregate instance's state is exactly `expected`.
    pub fn state<A: Aggregate>(self, instance: &Ref<A>, expected: A::State) -> Self {
        self.step(Step::State {
            stream: StreamId::of(instance),
            check: Check::Equals(Rc::new(expected)),
        })
    }

    /// An aggregate instance's state passes `holds`: check the fields that matter.
    pub fn state_is<A: Aggregate>(
        self,
        instance: &Ref<A>,
        holds: impl Fn(&A::State) -> bool + 'static,
    ) -> Self {
        self.step(Step::State {
            stream: StreamId::of(instance),
            check: Check::holds(holds),
        })
    }

    /// A view key's state is exactly `expected`.
    pub fn view<V: View>(self, key: &str, expected: V::State) -> Self {
        self.step(Step::View {
            view: V::NAME,
            key: key.to_string(),
            check: Some(Check::Equals(Rc::new(expected))),
        })
    }

    /// A view key's state passes `holds`.
    pub fn view_is<V: View>(self, key: &str, holds: impl Fn(&V::State) -> bool + 'static) -> Self {
        self.step(Step::View {
            view: V::NAME,
            key: key.to_string(),
            check: Some(Check::holds(holds)),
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

    pub(super) fn expect_call<O: Operation>(
        self,
        tag: Option<&str>,
        matches: impl Fn(&O) -> bool + 'static,
    ) -> Self {
        self.step(Step::Call {
            op: Op::of::<O>(tag),
            matches: Rc::new(move |args| args.downcast_ref::<O>().is_some_and(&matches)),
        })
    }

    /// A call to an external operation was made, with arguments that pass
    /// `matches`. Every call needs one: a stubbed call before it is answered,
    /// a real call before it is asserted. Each call is matched once, earliest first.
    pub fn call<O: Operation>(self, matches: impl Fn(&O) -> bool + 'static) -> Self {
        self.expect_call(None, matches)
    }

    /// Like [`call`](Self::call), naming the call so a later step can answer or assert exactly it.
    pub fn call_as<O: Operation>(self, tag: &str, matches: impl Fn(&O) -> bool + 'static) -> Self {
        self.expect_call(Some(tag), matches)
    }

    pub(super) fn answer<O: Operation>(self, tag: Option<&str>, answer: Answer) -> Self {
        self.step(Step::Answer {
            op: Op::of::<O>(tag),
            answer,
        })
    }

    /// Answer the only waiting call to a stubbed operation.
    pub fn succeed<O: Operation>(self, value: O::Output) -> Self {
        self.answer::<O>(None, Answer::Success(Rc::new(value)))
    }

    /// Answer the call a `call_as` step named.
    pub fn succeed_as<O: Operation>(self, tag: &str, value: O::Output) -> Self {
        self.answer::<O>(Some(tag), Answer::Success(Rc::new(value)))
    }

    /// Fail a waiting call with the operation's declared error, as when the vendor refuses.
    pub fn fail<O: Operation>(self, error: O::Error) -> Self {
        self.answer::<O>(None, Answer::Failure(Rc::new(error)))
    }

    pub fn fail_as<O: Operation>(self, tag: &str, error: O::Error) -> Self {
        self.answer::<O>(Some(tag), Answer::Failure(Rc::new(error)))
    }

    /// Fail a waiting call with a defect, as when the transport breaks: the
    /// policy or saga run that made it dies.
    pub fn die<O: Operation>(self, defect: &str) -> Self {
        self.answer::<O>(None, Answer::Die(defect.to_string()))
    }

    pub fn die_as<O: Operation>(self, tag: &str, defect: &str) -> Self {
        self.answer::<O>(Some(tag), Answer::Die(defect.to_string()))
    }

    pub(super) fn ended<O: Operation>(
        self,
        tag: Option<&str>,
        exit: Result<O::Output, O::Error>,
    ) -> Self {
        self.step(Step::Returned {
            op: Op::of::<O>(tag),
            expected: Rc::new(exit),
        })
    }

    /// A real call to an operation that is not stubbed returned this value.
    pub fn returned<O: Operation>(self, value: O::Output) -> Self {
        self.ended::<O>(None, Ok(value))
    }

    pub fn returned_as<O: Operation>(self, tag: &str, value: O::Output) -> Self {
        self.ended::<O>(Some(tag), Ok(value))
    }

    /// A real call to an operation that is not stubbed failed with this error.
    pub fn failed<O: Operation>(self, error: O::Error) -> Self {
        self.ended::<O>(None, Err(error))
    }

    pub fn failed_as<O: Operation>(self, tag: &str, error: O::Error) -> Self {
        self.ended::<O>(Some(tag), Err(error))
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
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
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
            value: Rc::new(value),
        })
    }

    /// Check where a saga run is. A run that dies fails the story unless a step asserts `Died`.
    pub fn saga<S: Saga>(self, key: &str, expected: SagaStatus<S::Output, S::Rejection>) -> Self {
        let status = match &expected {
            SagaStatus::NotStarted => "NotStarted",
            SagaStatus::Running => "Running",
            SagaStatus::Completed(_) => "Completed",
            SagaStatus::Rejected(_) => "Rejected",
            SagaStatus::Died => "Died",
        };
        self.step(Step::Saga {
            saga: S::NAME,
            key: key.to_string(),
            status,
            check: Rc::new(move |run| {
                let actual = saga_status::<S>(run);
                if actual == expected {
                    return Ok(());
                }
                Err((
                    format!("{expected:?}"),
                    match run {
                        Some(RunStatus::Died(defect)) => format!("Died({defect:?})"),
                        _ => format!("{actual:?}"),
                    },
                ))
            }),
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

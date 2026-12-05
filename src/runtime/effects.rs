use crate::domain::{Aggregate, Command, Operation, Receipt, Ref, Saga, Services, Signal, View};
use crate::model::SagaStart;
use crate::time::Timestamp;
use crate::value::{Opaque, short_type_name};
use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;
use std::time::Duration;

use super::{
    Adapter, Answer, Call, Note, Ran, RunStatus, Scheduled, Shared, TaskKind, Waiting, dispatch,
};

/// Return `Pending` once, saying why.
pub(super) async fn pause(rt: &Shared, note: Note) {
    let mut note = Some(note);
    poll_fn(|_| match note.take() {
        Some(note) => {
            rt.borrow_mut().note = Some(note);
            Poll::Pending
        }
        None => Poll::Ready(()),
    })
    .await;
}

/// End the task with a defect.
pub(super) async fn die<T>(rt: &Shared, defect: String) -> T {
    loop {
        pause(rt, Note::Died(defect.clone())).await;
    }
}

/// What a policy or a saga acts through: it sends commands, calls external
/// systems, reads the model, starts sagas and waits. Cheap to clone.
#[derive(Clone)]
pub struct Effects {
    pub(super) rt: Shared,
    pub(super) services: Services,
    pub(super) id_base: Rc<str>,
    pub(super) sent: Rc<Cell<u32>>,
    /// The saga run it belongs to, if any.
    pub(super) run: Option<Rc<(String, String)>>,
}

impl Effects {
    pub(crate) fn new(
        rt: Shared,
        services: Services,
        id_base: &str,
        run: Option<(String, String)>,
    ) -> Self {
        Effects {
            rt,
            services,
            id_base: id_base.into(),
            sent: Rc::new(Cell::new(0)),
            run: run.map(Rc::new),
        }
    }

    pub(crate) fn runtime(&self) -> Shared {
        self.rt.clone()
    }

    /// The time on the model's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        Timestamp(self.rt.borrow().now)
    }

    /// These effects, with a service provided to the commands sent through
    /// them: what a command's middleware would provide for a caller.
    #[must_use]
    pub fn with<T: 'static>(&self, service: T) -> Effects {
        Effects {
            services: self.services.clone().with(service),
            ..self.clone()
        }
    }

    /// Send a command: its reply, or the rejection it was refused with.
    ///
    /// # Errors
    /// The rejection the command was refused with.
    pub async fn send<C: Command>(&self, command: C) -> Result<Receipt<C::Reply>, C::Rejection> {
        // Each command is a turn of its own, so a story can order it among the others.
        pause(&self.rt, Note::Yielded(short_type_name::<C>().to_string())).await;
        self.sent.set(self.sent.get() + 1);
        let command_id = format!("{}:{}", self.id_base, self.sent.get());
        match dispatch(&self.rt, &command, &command_id, &self.services) {
            Ok(outcome) => outcome,
            Err(problem) => die(&self.rt, problem).await,
        }
    }

    /// Send a command when the clock reaches `at`. Scheduling the same
    /// command type for the same instance again replaces the earlier one.
    pub fn schedule_at<C: Command>(&self, at: Timestamp, command: C) {
        let name = format!(
            "{} ({}/{})",
            short_type_name::<C>(),
            <C::Aggregate as Aggregate>::NAME,
            command.target()
        );
        let mut inner = self.rt.borrow_mut();
        inner.scheduled.retain(|s| s.name != name);
        let order = inner.next();
        let cx = Effects {
            id_base: format!("scheduled {name} @{}", at.0).into(),
            sent: Rc::new(Cell::new(0)),
            run: None,
            ..self.clone()
        };
        inner.scheduled.push(Scheduled {
            at: at.0,
            name,
            order,
            start: Box::new(move || {
                Box::pin(async move {
                    // A scheduled command that is refused has nothing left to do.
                    let _ = cx.send(command).await;
                })
            }),
        });
    }

    /// Send a command once `after` has passed on the clock.
    pub fn schedule_in<C: Command>(&self, after: Duration, command: C) {
        self.schedule_at(self.now() + after, command);
    }

    /// Cancel a scheduled command; `false` when none was waiting.
    #[must_use]
    pub fn unschedule<C: Command>(&self, instance: &Ref<C::Aggregate>) -> bool {
        let name = format!("{} ({})", short_type_name::<C>(), instance.stream());
        let mut inner = self.rt.borrow_mut();
        let before = inner.scheduled.len();
        inner.scheduled.retain(|s| s.name != name);
        inner.scheduled.len() < before
    }

    /// An aggregate instance's state now.
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        let mut inner = self.rt.borrow_mut();
        inner.touch(instance.stream());
        inner.state_of::<A>(instance.id())
    }

    /// One key of a view now, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<V::State> {
        let mut inner = self.rt.borrow_mut();
        inner.touch(format!("view {}", V::NAME));
        inner.world().view::<V>(key).cloned()
    }

    /// Call an external system. A story answers the call when the operation
    /// is stubbed, and runs its adapter otherwise.
    ///
    /// # Errors
    /// The error the system refused with.
    ///
    /// # Panics
    /// When a story registered the adapter of another operation under this one.
    pub async fn call<O: Operation>(&self, operation: O) -> Result<O::Output, O::Error> {
        let (stubbed, adapter) = {
            let inner = self.rt.borrow();
            (
                inner.wiring.stubbed.contains(&TypeId::of::<O>()),
                inner.wiring.adapters.get(&TypeId::of::<O>()).cloned(),
            )
        };
        if stubbed {
            let slot = Rc::new(RefCell::new(None));
            {
                let mut inner = self.rt.borrow_mut();
                let task = inner.running();
                let waiting = Waiting {
                    slot: slot.clone(),
                    task,
                };
                inner.calls.push(Call::new(&operation, waiting));
            }
            loop {
                let answer = slot.borrow_mut().take();
                match answer {
                    Some(Answer::Success(value)) => {
                        return Ok(value
                            .as_any()
                            .downcast_ref::<O::Output>()
                            .expect("an answer of the operation's type")
                            .clone());
                    }
                    Some(Answer::Failure(error)) => {
                        return Err(error
                            .as_any()
                            .downcast_ref::<O::Error>()
                            .expect("an error of the operation's type")
                            .clone());
                    }
                    Some(Answer::Die(defect)) => return die(&self.rt, defect).await,
                    None => {
                        pause(
                            &self.rt,
                            Note::Parked {
                                wake_at: None,
                                signal: None,
                            },
                        )
                        .await;
                    }
                }
            }
        }
        let Some(adapter) = adapter else {
            let problem = format!(
                "{}.{} is called, and the story neither stubs it nor has an adapter for it",
                O::SYSTEM,
                O::NAME
            );
            return die(&self.rt, problem).await;
        };
        let adapter = adapter.downcast::<Adapter<O>>().unwrap_or_else(|_| {
            panic!(
                "the adapter of {}.{} is of another operation",
                O::SYSTEM,
                O::NAME
            )
        });
        let id = {
            let mut inner = self.rt.borrow_mut();
            let id = inner.next();
            inner
                .observed
                .push(Call::new(&operation, Ran { id, exit: None }));
            id
        };
        let result = adapter(operation).await;
        let exit: Rc<dyn Opaque> = Rc::new(result.clone());
        if let Some(call) = self
            .rt
            .borrow_mut()
            .observed
            .iter_mut()
            .find(|call| call.how.id == id)
        {
            call.how.exit = Some(exit);
        }
        result
    }

    /// Start a saga run, or do nothing when a run with this key was already started.
    ///
    /// # Panics
    /// When the saga is not one of the model's.
    pub fn start<S: Saga>(&self, key: impl Into<String>, input: S::Input) {
        let key = key.into();
        let mut inner = self.rt.borrow_mut();
        let Some(def) = inner.model.saga(S::NAME) else {
            panic!("the model {} has no saga {}", inner.model.name, S::NAME);
        };
        let run = (S::NAME.to_string(), key.clone());
        if inner.sagas.contains_key(&run) {
            return;
        }
        inner.sagas.insert(run.clone(), RunStatus::Running);
        let base = format!("saga {}/{key}", S::NAME);
        let cx = Effects::new(self.rt.clone(), self.services.clone(), &base, Some(run));
        let start = def
            .start
            .downcast_ref::<SagaStart<S>>()
            .unwrap_or_else(|| panic!("two sagas are named {}", S::NAME))
            .clone();
        inner.spawn(
            base,
            None,
            TaskKind::Saga {
                name: S::NAME.to_string(),
                key: key.clone(),
            },
            Box::new(move || start(cx, key, input)),
        );
    }

    /// Wait until this much time has passed on the clock.
    pub async fn sleep(&self, duration: Duration) {
        let deadline = (self.now() + duration).0;
        while self.rt.borrow().now < deadline {
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: Some(deadline),
                    signal: None,
                },
            )
            .await;
        }
    }

    pub(super) async fn await_signal<S: Signal>(&self, deadline: Option<i64>) -> Option<S::Value> {
        let Some(run) = self.run.clone() else {
            return die(
                &self.rt,
                format!("{} is waited for outside a saga run", S::NAME),
            )
            .await;
        };
        let key = (run.0.clone(), run.1.clone(), S::NAME.to_string());
        loop {
            let found = self.rt.borrow().signals.get(&key).cloned();
            if let Some(value) = found {
                return match value.as_any().downcast_ref::<S::Value>() {
                    Some(value) => Some(value.clone()),
                    None => die(
                        &self.rt,
                        format!(
                            "the signal {} was given {value:?}, which is not a value of its type",
                            S::NAME
                        ),
                    )
                    .await,
                };
            }
            if deadline.is_some_and(|at| self.rt.borrow().now >= at) {
                return None;
            }
            pause(
                &self.rt,
                Note::Parked {
                    wake_at: deadline,
                    signal: Some(S::NAME.to_string()),
                },
            )
            .await;
        }
    }

    /// In a saga: wait for a signal, however long it takes.
    pub async fn wait<S: Signal>(&self) -> S::Value {
        match self.await_signal::<S>(None).await {
            Some(value) => value,
            None => die(&self.rt, "a wait without a deadline ended".to_string()).await,
        }
    }

    /// In a saga: wait for a signal, or `None` once `timeout` has passed on the clock.
    pub async fn wait_for<S: Signal>(&self, timeout: Duration) -> Option<S::Value> {
        let deadline = (self.now() + timeout).0;
        self.await_signal::<S>(Some(deadline)).await
    }
}

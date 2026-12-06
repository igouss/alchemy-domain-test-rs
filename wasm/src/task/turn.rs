//! A task's turns: the loop that performs a handler's effects, and holds
//! the task's turn while its JavaScript may still run.

use super::fx::{Fx, Request};
use super::perform;
use crate::def::ModelDef;
use crate::js;
use crate::value::Thrown;
use alchemy_domain_test::dynamic::DynEffects;
use alchemy_domain_test::effects::Effects;
use js_sys::Function;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Poll, Waker};
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub(super) struct Mailbox {
    pub(super) queue: VecDeque<Request>,
    /// The latest idle tick asked for, and the latest that came.
    asked: u64,
    idle: u64,
    /// How the handler's own promise settled.
    done: Option<Result<JsValue, JsValue>>,
    waker: Option<Waker>,
    /// The task is gone: its effects are never answered.
    pub(super) closed: bool,
}

impl Mailbox {
    pub(super) fn wake(cell: &RefCell<Mailbox>) {
        let waker = cell.borrow_mut().waker.take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Closes the mailbox when its task's future is dropped.
struct Close(Rc<RefCell<Mailbox>>);

impl Drop for Close {
    fn drop(&mut self) {
        let mut mailbox = self.0.borrow_mut();
        mailbox.closed = true;
        mailbox.queue.clear();
        mailbox.waker = None;
    }
}

/// Run a JavaScript handler as a task: start it with an `Fx`, perform what it
/// asks for, and answer with what its promise resolved with. A handler that
/// throws, or whose promise rejects, ends the task with that defect.
pub(super) async fn run_task(
    def: &ModelDef,
    cx: &Effects,
    start: impl FnOnce(JsValue) -> Result<JsValue, JsValue>,
) -> JsValue {
    let mailbox = Rc::new(RefCell::new(Mailbox::default()));
    let _close = Close(mailbox.clone());
    let fx = JsValue::from(Fx {
        mailbox: mailbox.clone(),
        span: cx.span().cloned(),
        host: None,
    });
    let returned = match start(fx) {
        Ok(returned) => returned,
        Err(error) => return cx.defect(Thrown::defect(error)).await,
    };
    let settled = mailbox.clone();
    let on_settled = Closure::once_into_js(move |fulfilled: bool, value: JsValue| {
        settled.borrow_mut().done = Some(if fulfilled { Ok(value) } else { Err(value) });
        Mailbox::wake(&settled);
    });
    js::watch(&returned, &on_settled);
    // Effects asked for and not yet ended, performed together, each polled once
    // per poll of the task (so a saga's yield is still a turn of its own).
    let mut running: Vec<InFlight<'_>> = Vec::new();
    // JavaScript may still run: the handler started, or a promise of it settled.
    let mut active = true;
    loop {
        loop {
            let next = mailbox.borrow_mut().queue.pop_front();
            let Some(Request {
                effect,
                host,
                resolve,
                reject,
            }) = next
            else {
                break;
            };
            let performed: Performed<'_> = match host {
                None => Box::pin(perform(def, cx, effect)),
                Some(span) => {
                    let hosted = cx.in_span(span);
                    Box::pin(async move { perform(def, &hosted, effect).await })
                }
            };
            running.push((performed, resolve, reject));
            active = true;
        }
        let ended = poll_fn(|context| {
            let mut ended = Vec::new();
            let mut at = 0;
            while at < running.len() {
                if let Poll::Ready(result) = running[at].0.as_mut().poll(context) {
                    let (_, resolve, reject) = running.remove(at);
                    ended.push((result, resolve, reject));
                } else {
                    at += 1;
                }
            }
            Poll::Ready(ended)
        })
        .await;
        for (result, resolve, reject) in ended {
            let (settle, value) = match result {
                Ok(value) => (resolve, value),
                Err(error) => (reject, error),
            };
            let _ = settle.call1(&JsValue::UNDEFINED, &value);
            active = true;
        }
        let done = mailbox.borrow_mut().done.take();
        match done {
            Some(Ok(value)) => return value,
            Some(Err(error)) => return cx.defect(Thrown::defect(error)).await,
            None => {}
        }
        poll_fn(|context| {
            mailbox.borrow_mut().waker = Some(context.waker().clone());
            Poll::Ready(())
        })
        .await;
        if active || running.is_empty() {
            active = hold_turn(cx, &mailbox, active).await;
        } else {
            // Every effect in flight waits on the story, the clock or a real
            // call, as its own pause said (their notes merge): wait with them.
            let mut waited = false;
            poll_fn(|_| {
                if waited {
                    Poll::Ready(())
                } else {
                    waited = true;
                    Poll::Pending
                }
            })
            .await;
        }
    }
}

/// Hold the task's turn until its handler asks for more or ends: `true`.
/// When the handler may still run (`active`), also until the host is idle:
/// `false`, and the task can wait on its effects in flight instead.
async fn hold_turn(cx: &Effects, mailbox: &Rc<RefCell<Mailbox>>, active: bool) -> bool {
    let tick = active.then(|| {
        let tick = {
            let mut mailbox = mailbox.borrow_mut();
            mailbox.asked += 1;
            mailbox.asked
        };
        let ticked = mailbox.clone();
        js::idle(&Closure::once_into_js(move || {
            ticked.borrow_mut().idle = tick;
            Mailbox::wake(&ticked);
        }));
        tick
    });
    loop {
        cx.hold().await;
        {
            let mailbox = mailbox.borrow();
            if !mailbox.queue.is_empty() || mailbox.done.is_some() {
                return true;
            }
            if tick.is_some_and(|tick| mailbox.idle >= tick) {
                return false;
            }
        }
        // Polled for another reason: keep the turn.
        poll_fn(|context| {
            mailbox.borrow_mut().waker = Some(context.waker().clone());
            Poll::Ready(())
        })
        .await;
    }
}

/// An effect being performed: what settles its promise.
type Performed<'a> = Pin<Box<dyn Future<Output = Result<JsValue, JsValue>> + 'a>>;

type InFlight<'a> = (Performed<'a>, Function, Function);

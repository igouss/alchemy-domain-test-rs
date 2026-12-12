//! Real calls to external operations, through the adapters a story was
//! given, and JavaScript promises as futures.

use super::result_of;
use crate::js::{self, invalid};
use crate::telemetry;
use crate::value::{Thrown, js_of};
use alchemy_domain_test::dynamic::{Fault, Name, Val};
use alchemy_domain_test::message::Exit;
use alchemy_domain_test::telemetry::SpanContext;
use js_sys::Function;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use wasm_bindgen::prelude::*;

/// What a promise settled with, once it has, and the task waiting for it.
#[derive(Default)]
struct Settlement {
    outcome: Option<Result<JsValue, JsValue>>,
    waker: Option<Waker>,
}

/// A JavaScript promise as a future.
pub(super) struct Settled(Rc<RefCell<Settlement>>);

impl Settled {
    pub(super) fn new(value: &JsValue) -> Settled {
        let slot = Rc::new(RefCell::new(Settlement::default()));
        let set = slot.clone();
        let on_settled = Closure::once_into_js(move |fulfilled: bool, value: JsValue| {
            let waker = {
                let mut slot = set.borrow_mut();
                slot.outcome = Some(if fulfilled { Ok(value) } else { Err(value) });
                slot.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        js::watch(value, &on_settled);
        Settled(slot)
    }
}

impl Future for Settled {
    type Output = Result<JsValue, JsValue>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.0.borrow_mut();
        if let Some(result) = slot.outcome.take() {
            return Poll::Ready(result);
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// A real call to an operation, through the adapter a story was given,
/// with the span it runs in when the adapter observes its calls. A call
/// whose adapter throws or rejects died, with the error as its defect; one
/// whose adapter answers something else is a fault.
pub(crate) async fn adapt(
    adapter: Function,
    operation: Name,
    args: Val,
    span: Option<SpanContext>,
) -> Result<Exit<Val, Val>, Fault> {
    let args = js_of(&args, "an operation's arguments")?.to_js();
    let span = telemetry::context_js(span.as_ref());
    let returned = match adapter.call2(&JsValue::UNDEFINED, &args, &span) {
        Ok(returned) => returned,
        Err(error) => return Ok(Exit::Die(Thrown::defect(error))),
    };
    match Settled::new(&returned).await {
        Ok(value) => match result_of(&value) {
            Ok(result) => Ok(Exit::from(result.map(Val::new).map_err(Val::new))),
            Err(problem) => Err(js::fault(invalid(format!(
                "the adapter of {operation} answered with {problem}"
            )))),
        },
        Err(error) => Ok(Exit::Die(Thrown::defect(error))),
    }
}

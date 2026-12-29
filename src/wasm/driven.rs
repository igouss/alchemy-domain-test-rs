//! A future that JavaScript drives: a story's run, a host's settle, or a
//! wait for a saga run's result. `runtime.js`'s `drive` polls it once
//! at the start and again each time it is woken, and settles the promise it
//! returned with what the future ends with.

use crate::wasm::js;
use crate::wasm::telemetry::Failed;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use wasm_bindgen::prelude::*;

thread_local! {
    /// How to wake each future that is going: a JavaScript function that polls it again.
    static WAKERS: RefCell<HashMap<u32, js_sys::Function>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

struct JsWaker(u32);

impl Wake for JsWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let wake = WAKERS.with(|wakers| wakers.borrow().get(&self.0).cloned());
        if let Some(wake) = wake {
            let _ = wake.call0(&JsValue::UNDEFINED);
        }
    }
}

/// What a driven future ends with: the value its promise resolves with, or
/// the error it rejects with.
pub(crate) type Running = Pin<Box<dyn Future<Output = Result<JsValue, JsValue>>>>;

/// A future JavaScript drives (a story's run, a host's settle, a wait for
/// a saga run's result): `runtime.js`'s `drive` polls it.
#[wasm_bindgen]
pub struct Driven {
    id: u32,
    running: Option<Running>,
    /// What a telemetry function threw: the promise rejects with it.
    telemetry: Failed,
    busy: Option<std::rc::Rc<Cell<bool>>>,
}

impl std::fmt::Debug for Driven {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Driven").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Drop for Driven {
    fn drop(&mut self) {
        WAKERS.with(|wakers| wakers.borrow_mut().remove(&self.id));
    }
}

impl Driven {
    #[must_use]
    pub(crate) fn new(running: Running, telemetry: Failed) -> Driven {
        Driven::new_with_busy(running, telemetry, None)
    }

    #[must_use]
    pub(crate) fn new_with_busy(
        running: Running,
        telemetry: Failed,
        busy: Option<std::rc::Rc<Cell<bool>>>,
    ) -> Driven {
        let id = NEXT.with(|next| {
            next.set(next.get().wrapping_add(1));
            next.get()
        });
        Driven { id, running: Some(running), telemetry, busy }
    }
}

#[wasm_bindgen]
impl Driven {
    /// Run until the future waits: `undefined` while it goes on, and
    /// `{value}` once it ends with `value`.
    ///
    /// # Errors
    /// What it ended with, a telemetry function's error, or the panic of
    /// the module.
    pub fn poll(&mut self, wake: js_sys::Function) -> Result<JsValue, JsValue> {
        struct PollBusy<'a>(Option<&'a Cell<bool>>);
        impl Drop for PollBusy<'_> {
            fn drop(&mut self) {
                if let Some(flag) = self.0 {
                    flag.set(false);
                }
            }
        }
        crate::wasm::poisoned()?;
        WAKERS.with(|wakers| wakers.borrow_mut().insert(self.id, wake));
        let Some(running) = self.running.as_mut() else {
            return Err(js::invalid("it already ended"));
        };
        let waker = Waker::from(Arc::new(JsWaker(self.id)));
        let busy_guard = if let Some(flag) = self.busy.as_deref() {
            if flag.replace(true) {
                return Err(js::invalid(
                    "cannot call the host synchronously from inside a model or telemetry callback",
                ));
            }
            PollBusy(Some(flag))
        } else {
            PollBusy(None)
        };
        let polled = running.as_mut().poll(&mut Context::from_waker(&waker));
        drop(busy_guard);
        // A panic in a call from a callback back into the module traps that
        // call only, and the callback's caller may have caught it: stop here.
        if let Err(panicked) = crate::wasm::poisoned() {
            self.running = None;
            return Err(panicked);
        }
        // A telemetry function failed: it rejects with its error, the first
        // thing that went wrong, whatever the future did after.
        if let Some(error) = self.telemetry.error() {
            self.running = None;
            return Err(error);
        }
        match polled {
            Poll::Pending => Ok(JsValue::UNDEFINED),
            Poll::Ready(ended) => {
                self.running = None;
                ended.map(|value| js::object(&[("value", value)]))
            }
        }
    }
}

//! The adapters of real calls, as `runStory`'s and `createHost`'s options
//! give them: `adapters: { System: { operation: adapter } }`, each a
//! function or `{call, observesCalls}`.

use crate::def::ModelDef;
use crate::js::{self, get, invalid};
use crate::task;
use alchemy_domain_test::dynamic::{Fault, Name, OperationAdapter, OperationRef, Val};
use alchemy_domain_test::message::Exit;
use js_sys::{Function, Object};
use std::future::Future;
use std::pin::Pin;
use wasm_bindgen::{JsCast, JsValue};

/// How a real call ends: as the adapter said, or the fault of an adapter
/// that answered what it may not.
type Called = Pin<Box<dyn Future<Output = Result<Exit<Val, Val>, Fault>>>>;

/// The adapter of one operation.
pub struct Adapting {
    pub operation: OperationRef,
    call: Function,
    /// `call` records each call's span and count itself: it is given the
    /// span of the task making the call.
    pub observes_calls: bool,
}

impl Adapting {
    /// The adapter, for the runtime: given the arguments, and the span of
    /// the task making the call when the adapter observes its calls.
    pub fn adapter(&self) -> OperationAdapter {
        let call = self.call.clone();
        let operation = Name::from(self.operation.full_name());
        let call = move |args, span| -> Called {
            Box::pin(task::adapt(call.clone(), operation.clone(), args, span))
        };
        if self.observes_calls {
            OperationAdapter::observing(call)
        } else {
            OperationAdapter::new(move |args| call(args, None))
        }
    }
}

/// The adapters `options.adapters` gives, each for an operation the model
/// declares that is not `stubbed` (by the operation's place in the model).
///
/// # Errors
/// `INVALID`: an adapter of the wrong shape, for an operation the model
/// does not declare, or for one the story stubs.
pub fn read(def: &ModelDef, options: &JsValue, stubbed: &[bool]) -> Result<Vec<Adapting>, JsValue> {
    let adapters = get(options, "adapters");
    if adapters.is_undefined() {
        return Ok(Vec::new());
    }
    if !adapters.is_object() {
        return Err(invalid("options.adapters must be an object of systems"));
    }
    let mut read = Vec::new();
    for system in Object::keys(adapters.unchecked_ref::<Object>()).iter() {
        let system = js::string(&system, "a system's name")?;
        let operations = get(&adapters, &system);
        if !operations.is_object() {
            return Err(invalid(format!(
                "options.adapters.{system} must be an object of operations"
            )));
        }
        for operation in Object::keys(operations.unchecked_ref::<Object>()).iter() {
            let operation = js::string(&operation, "an operation's name")?;
            let at = def.operation(&system, &operation)?;
            if stubbed[at] {
                return Err(invalid(format!(
                    "{system}.{operation} is stubbed and has an adapter: a call to it can only be one"
                )));
            }
            let (call, observes_calls) = adapter_of(
                &get(&operations, &operation),
                &format!("the adapter of {system}.{operation}"),
            )?;
            read.push(Adapting {
                operation: def.operations[at].reference(),
                call,
                observes_calls,
            });
        }
    }
    Ok(read)
}

/// An adapter as `options.adapters` gives it: a function, or `{call,
/// observesCalls}`, `observesCalls` saying that `call` records each call's
/// span and count itself. Its function, and whether it does.
fn adapter_of(adapter: &JsValue, what: &str) -> Result<(Function, bool), JsValue> {
    if let Some(call) = adapter.dyn_ref::<Function>() {
        return Ok((call.clone(), false));
    }
    if !adapter.is_object() {
        return Err(invalid(format!(
            "{what} must be a function or {{call, observesCalls}}, not {}",
            js::describe(adapter)
        )));
    }
    Ok((
        js::function(&get(adapter, "call"), &format!("{what}.call"))?,
        js::flag(
            &get(adapter, "observesCalls"),
            &format!("{what}.observesCalls"),
        )?,
    ))
}

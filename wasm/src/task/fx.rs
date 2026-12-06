//! What a handler asks for: the `Fx` it is given, and the effects its
//! methods queue for the task to perform.

use super::turn::Mailbox;
use crate::js;
use crate::shapes::{self, Provided};
use crate::telemetry;
use crate::value::JsVal;
use alchemy_domain_test::effects::Due;
use alchemy_domain_test::rewrite::RewriteOptions;
use alchemy_domain_test::telemetry::SpanContext;
use js_sys::{Function, Promise};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

pub(super) enum Effect {
    Send {
        command: JsVal,
        services: Provided,
        /// The id its caller sends it under, if it names one.
        command_id: Option<String>,
    },
    Call {
        system: String,
        operation: String,
        args: JsVal,
    },
    State {
        aggregate: String,
        id: String,
    },
    View {
        view: String,
        key: String,
    },
    Scheduling(Scheduling),
    Saga(SagaEffect),
    Revision(Revision),
    Shred(String),
    Open(JsVal),
    Seal {
        subject: String,
        value: JsVal,
    },
    Settle(JsVal),
    Sleep(u64),
    Wait {
        signal: String,
        timeout: Option<u64>,
    },
    /// End the task interrupted.
    Interrupted,
    Now,
}

/// `fx.schedule` and `fx.unschedule`.
pub(super) enum Scheduling {
    Schedule {
        command: JsVal,
        /// What a policy or saga provided around it, by key: it travels with
        /// the command to its `decide`, as upstream's request context does.
        services: Provided,
        due: Due,
    },
    Unschedule {
        aggregate: String,
        id: String,
        command_id: String,
    },
}

/// `fx.start`, `fx.signal`, `fx.status` and `fx.result`: a saga run's handle.
pub(super) enum SagaEffect {
    Start {
        saga: String,
        key: String,
        input: JsVal,
    },
    Signal {
        saga: String,
        key: String,
        signal: String,
        value: JsVal,
    },
    Status {
        saga: String,
        key: String,
    },
    Result {
        saga: String,
        key: String,
    },
    Interrupt {
        saga: String,
        key: String,
    },
}

/// `fx.rewrite` and `fx.compact`.
pub(super) enum Revision {
    Rewrite {
        aggregate: String,
        id: String,
        rewrite: String,
        input: JsVal,
        options: RewriteOptions,
    },
    Compact {
        aggregate: String,
        id: String,
        compaction: String,
    },
}

pub(super) struct Request {
    pub(super) effect: Effect,
    /// The span the handler opened that it asked for it in, if any.
    pub(super) host: Option<SpanContext>,
    pub(super) resolve: Function,
    pub(super) reject: Function,
}

/// What a policy or saga handler acts through. Every method returns a promise;
/// see wasm/docs/the-api/fx.md for what each resolves with.
#[wasm_bindgen]
pub struct Fx {
    pub(super) mailbox: Rc<RefCell<Mailbox>>,
    /// The span the policy's reaction or the saga run runs in.
    pub(super) span: Option<SpanContext>,
    /// A span the handler opened inside that one, which what it asks for
    /// through this `Fx` continues (`fx.within`).
    pub(super) host: Option<SpanContext>,
}

impl std::fmt::Debug for Fx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fx")
            .field("span", &self.span)
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl Fx {
    /// Queue the effect `effect` reads from the method's arguments: a
    /// promise of its outcome, or rejected with what was wrong with them.
    fn request(&self, effect: impl FnOnce() -> Result<Effect, JsValue>) -> Promise {
        let effect = match effect() {
            Ok(effect) => effect,
            Err(error) => return Promise::reject(&error),
        };
        if self.mailbox.borrow().closed {
            return js::never();
        }
        let mut settle = None;
        let promise = Promise::new(&mut |resolve, reject| settle = Some((resolve, reject)));
        let (resolve, reject) = settle.expect("a promise's executor runs at once");
        self.mailbox.borrow_mut().queue.push_back(Request {
            effect,
            host: self.host.clone(),
            resolve,
            reject,
        });
        Mailbox::wake(&self.mailbox);
        promise
    }
}

#[wasm_bindgen]
impl Fx {
    /// The context of the span the policy's reaction or the saga run runs in,
    /// `{traceId, spanId, sampled}`: where the handler's annotations go.
    /// `undefined` when nothing records spans.
    #[must_use]
    #[wasm_bindgen(getter)]
    pub fn span(&self) -> JsValue {
        telemetry::context_js(self.span.as_ref())
    }

    /// The same effects, asked for inside a span the handler opened in the
    /// one it runs in (its context, `{traceId, spanId, sampled}`, minted by
    /// the story's tracer): what they send, schedule, call, rewrite or
    /// compact is that span's child, and a saga run they start links to it.
    ///
    /// # Errors
    /// `INVALID`: `span` is not a span's context.
    pub fn within(&self, span: &JsValue) -> Result<Fx, JsValue> {
        Ok(Fx {
            mailbox: self.mailbox.clone(),
            span: self.span.clone(),
            host: Some(telemetry::context_of(span)?),
        })
    }

    /// Send a command: `{ok: true, value: reply, stream, version, events, commits}` or
    /// `{ok: false, error: rejection}`. `services` (`{key: value}`, optional) are what the
    /// caller provided around the send: they reach the command's `decide` as the story's
    /// provided services do, over them. `options` (optional): `{commandId}`, an id of the
    /// caller's to send it under (as a host's `send` takes it): sent again under it, it answers
    /// its first receipt; another command under it fails `{_tag: "CommandIdReused", commandId}`.
    pub fn send(&self, command: &JsValue, services: &JsValue, options: &JsValue) -> Promise {
        self.request(|| {
            let command_id = js::get(options, "commandId");
            Ok(Effect::Send {
                command: JsVal::from_js(command)?,
                services: shapes::services(services, "the services given with a command")?,
                command_id: js::optional_string(&command_id, "fx.send's commandId")?,
            })
        })
    }

    /// Call an external operation: `{ok: true, value}` or `{ok: false, error}`.
    pub fn call(&self, system: &JsValue, operation: &JsValue, args: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Call {
                system: js::string(system, "fx.call's system")?,
                operation: js::string(operation, "fx.call's operation")?,
                args: JsVal::from_js(args)?,
            })
        })
    }

    /// Send a command later: `when` is `{at: millis}` or `{after: millis}`,
    /// with an optional `commandId`; resolves with `{commandId, at}`.
    /// Scheduling under an id the instance has replaces that command.
    pub fn schedule(&self, command: &JsValue, when: &JsValue, services: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Scheduling(Scheduling::Schedule {
                command: JsVal::from_js(command)?,
                services: shapes::services(services, "the services given with a command")?,
                due: shapes::due(when, "fx.schedule")?,
            }))
        })
    }

    /// Cancel a scheduled command by its id: `{ok: true}`, or `{ok: false,
    /// error: {_tag, aggregate, id, commandId}}` with `_tag` `AlreadyExecuted`,
    /// `AlreadyCancelled` or `NotScheduled`.
    pub fn unschedule(&self, aggregate: &JsValue, id: &JsValue, command_id: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Scheduling(Scheduling::Unschedule {
                aggregate: js::string(aggregate, "fx.unschedule's aggregate")?,
                id: js::key(id, "fx.unschedule's id")?,
                command_id: js::string(command_id, "fx.unschedule's commandId")?,
            }))
        })
    }

    /// An aggregate instance's state now.
    pub fn state(&self, aggregate: &JsValue, id: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::State {
                aggregate: js::string(aggregate, "fx.state's aggregate")?,
                id: js::key(id, "fx.state's id")?,
            })
        })
    }

    /// A view key's state now, or `undefined` when no event reached it.
    pub fn view(&self, view: &JsValue, key: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::View {
                view: js::string(view, "fx.view's view")?,
                key: js::key(key, "fx.view's key")?,
            })
        })
    }

    /// Start a saga run; nothing when a run with this key was started already.
    pub fn start(&self, saga: &JsValue, key: &JsValue, input: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Saga(SagaEffect::Start {
                saga: js::string(saga, "fx.start's saga")?,
                key: js::key(key, "fx.start's key")?,
                input: JsVal::from_js(input)?,
            }))
        })
    }

    /// Complete a signal a saga run waits for (or will): `undefined`.
    pub fn signal(
        &self,
        saga: &JsValue,
        key: &JsValue,
        signal: &JsValue,
        value: &JsValue,
    ) -> Promise {
        self.request(|| {
            Ok(Effect::Saga(SagaEffect::Signal {
                saga: js::string(saga, "fx.signal's saga")?,
                key: js::key(key, "fx.signal's key")?,
                signal: js::string(signal, "fx.signal's signal")?,
                value: JsVal::from_js(value)?,
            }))
        })
    }

    /// Where a saga run is: `{_tag: "NotStarted" | "Running" | "Interrupted"}`,
    /// `{_tag: "Completed", result}`, `{_tag: "Rejected", rejection}` or
    /// `{_tag: "Died", defect}`.
    pub fn status(&self, saga: &JsValue, key: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Saga(SagaEffect::Status {
                saga: js::string(saga, "fx.status's saga")?,
                key: js::key(key, "fx.status's key")?,
            }))
        })
    }

    /// Stop a saga run where it waits (upstream's `run.interrupt`): `undefined`.
    /// A run not started, or already ended, is left as it is.
    pub fn interrupt(&self, saga: &JsValue, key: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Saga(SagaEffect::Interrupt {
                saga: js::string(saga, "fx.interrupt's saga")?,
                key: js::key(key, "fx.interrupt's key")?,
            }))
        })
    }

    /// End the task interrupted (upstream's `Effect.interrupt`): a saga run
    /// ends `{_tag: "Interrupted"}`, a policy's reaction fails. The promise
    /// never settles.
    pub fn interrupted(&self) -> Promise {
        self.request(|| Ok(Effect::Interrupted))
    }

    /// Wait for a saga run to end: `{ok: true, value}` or `{ok: false, error}`.
    /// A run that dies ends the waiting task with its defect; one interrupted
    /// rejects with `INTERRUPTED`.
    pub fn result(&self, saga: &JsValue, key: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Saga(SagaEffect::Result {
                saga: js::string(saga, "fx.result's saga")?,
                key: js::key(key, "fx.result's key")?,
            }))
        })
    }

    /// Run one of the model's rewrites on an instance, with its input
    /// (`{_tag, ...fields}`): `{ok: true, value: {stream, aggregate, id,
    /// rewriteId, changed}}`, or `{ok: false, error: {_tag: "InvariantBroken",
    /// aggregate, id, rewrite, invariant}}`. Every view and projection has
    /// followed it when it resolves. `options` (optional): `{rewriteId}`, an id
    /// of the caller's to run it under (as a host's `rewrite` takes it): run
    /// again under an id the instance has seen, it changes nothing and answers
    /// the first receipt. Without one the id is derived from the task.
    pub fn rewrite(
        &self,
        aggregate: &JsValue,
        id: &JsValue,
        rewrite: &JsValue,
        input: &JsValue,
        options: &JsValue,
    ) -> Promise {
        self.request(|| {
            Ok(Effect::Revision(Revision::Rewrite {
                aggregate: js::string(aggregate, "fx.rewrite's aggregate")?,
                id: js::key(id, "fx.rewrite's id")?,
                rewrite: js::string(rewrite, "fx.rewrite's rewrite")?,
                input: JsVal::from_js(input)?,
                options: shapes::rewrite_options(options, "fx.rewrite")?,
            }))
        })
    }

    /// Compact an instance with one of the model's compactions:
    /// `{ok: true, value: {stream, version, compacted}}`, or `{ok: false,
    /// error: {_tag: "CompactionLossy", aggregate, id, compaction}}`.
    pub fn compact(&self, aggregate: &JsValue, id: &JsValue, compaction: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Revision(Revision::Compact {
                aggregate: js::string(aggregate, "fx.compact's aggregate")?,
                id: js::key(id, "fx.compact's id")?,
                compaction: js::string(compaction, "fx.compact's compaction")?,
            }))
        })
    }

    /// Shred a subject's key in the story's vault: nothing sealed for them
    /// opens afterwards. Resolves with nothing.
    pub fn shred(&self, subject: &JsValue) -> Promise {
        self.request(|| js::string(subject, "fx.shred's subject").map(Effect::Shred))
    }

    /// Open a sealed value (`{subject, box}`): `{ok: true, value: {value}}`
    /// with what it holds, `{ok: true, value: null}` once its subject's key
    /// is shredded, or `{ok: false, error: {_tag: "VaultError", subject,
    /// reason}}` for a box the story's vault did not seal.
    pub fn open(&self, sealed: &JsValue) -> Promise {
        self.request(|| JsVal::from_js(sealed).map(Effect::Open))
    }

    /// Seal a value for a subject, as the story's vault seals what a command
    /// carries: the sealed value, `{subject, box}`.
    pub fn seal(&self, subject: &JsValue, value: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Seal {
                subject: js::string(subject, "fx.seal's subject")?,
                value: JsVal::from_js(value)?,
            })
        })
    }

    /// Seal every value in `value` still plain (`{subject, box: "plain.<json>"}`),
    /// as the runtime seals what a command carries as it arrives (upstream's
    /// `vault.settle`): the value with each sealed, or as it is when none is.
    pub fn settle(&self, value: &JsValue) -> Promise {
        self.request(|| JsVal::from_js(value).map(Effect::Settle))
    }

    /// Wait until this many milliseconds have passed on the story's clock.
    pub fn sleep(&self, ms: &JsValue) -> Promise {
        self.request(|| js::millis(ms, "fx.sleep's duration").map(Effect::Sleep))
    }

    /// In a saga: wait for a signal, however long it takes; resolves with its value.
    pub fn wait(&self, signal: &JsValue) -> Promise {
        self.request(|| {
            js::string(signal, "fx.wait's signal").map(|signal| Effect::Wait {
                signal,
                timeout: None,
            })
        })
    }

    /// In a saga: wait for a signal at most `ms`: `{ok: true, value}`, or `{ok: false}` once the time is up.
    #[wasm_bindgen(js_name = waitFor)]
    pub fn wait_for(&self, signal: &JsValue, ms: &JsValue) -> Promise {
        self.request(|| {
            Ok(Effect::Wait {
                signal: js::string(signal, "fx.waitFor's signal")?,
                timeout: Some(js::millis(ms, "fx.waitFor's timeout")?),
            })
        })
    }

    /// The time on the story's clock, in epoch milliseconds.
    pub fn now(&self) -> Promise {
        self.request(|| Ok(Effect::Now))
    }
}

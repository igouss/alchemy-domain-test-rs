//! A story's or a host's telemetry, forwarded to JavaScript: a `Tracer` and
//! a `Meter` that call the functions `runStory`'s or `createHost`'s options
//! give (`tracer` and `meter`). The JavaScript tracer owns span identity:
//! `start` answers the context it minted, and every later call names the
//! span by it.

use crate::js::{self, callback_error, get, invalid};
use alchemy_domain_test::host::HostBuilder;
use alchemy_domain_test::story::Story;
use alchemy_domain_test::telemetry::{
    AttributeKey, AttributeValue, Attributes, Counter, Histogram, Meter, MetricAttributes,
    SpanContext, SpanExit, SpanId, SpanKind, SpanStart, TraceId, Tracer,
};
use alchemy_domain_test::time::Timestamp;
use js_sys::{Array, Function, Object, Reflect};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsValue;

/// The first error a telemetry function threw (or the first answer it gave
/// that is not a span's context, or the first integer it would be given that
/// is past a JS number's): the run rejects with it when its poll ends (a host
/// fails every later operation that runs the model with it), and nothing is
/// forwarded after it.
#[derive(Debug, Clone, Default)]
pub struct Failed(Rc<RefCell<Option<JsValue>>>);

impl Failed {
    fn set(&self, error: JsValue) {
        let mut slot = self.0.borrow_mut();
        if slot.is_none() {
            *slot = Some(error);
        }
    }

    fn is_set(&self) -> bool {
        self.0.borrow().is_some()
    }

    /// The error, if a telemetry function failed: it stays, as nothing is
    /// forwarded after it.
    pub fn error(&self) -> Option<JsValue> {
        self.0.borrow().clone()
    }

    /// Call a telemetry function with `args`, unless one failed already: its
    /// answer, or `None` once anything failed.
    fn call(
        &self,
        what: &str,
        function: &Function,
        args: impl FnOnce() -> Result<Array, JsValue>,
    ) -> Option<JsValue> {
        if self.is_set() {
            return None;
        }
        let answer = args().and_then(|args| {
            (function.apply(&JsValue::UNDEFINED, &args))
                .map_err(|error| callback_error(&format!("{what} threw"), &error))
        });
        answer.map_err(|error| self.set(error)).ok()
    }
}

/// The telemetry `options` name, if any: `tracer: {start, attribute, event,
/// end}` and `meter: {add, record}`, and the span the story or the host
/// runs in, `parentSpan` (a context), which what it starts continues.
pub struct Telemetry {
    tracer: Option<JsTracer>,
    meter: Option<JsMeter>,
    parent: Option<SpanContext>,
    failed: Failed,
}

impl Telemetry {
    /// Read them from `options`.
    ///
    /// # Errors
    /// `INVALID`: one is not an object of those functions, or `parentSpan`
    /// not a span's context.
    pub fn read(options: &JsValue) -> Result<Telemetry, JsValue> {
        let failed = Failed::default();
        let tracer = get(options, "tracer");
        let tracer = if tracer.is_undefined() {
            None
        } else {
            let function =
                |name: &str| js::function(&get(&tracer, name), &format!("options.tracer.{name}"));
            Some(JsTracer {
                start: function("start")?,
                attribute: function("attribute")?,
                event: function("event")?,
                end: function("end")?,
                failed: failed.clone(),
            })
        };
        let parent = get(options, "parentSpan");
        let parent = if parent.is_undefined() {
            None
        } else {
            Some(context_of(&parent)?)
        };
        let meter = get(options, "meter");
        let meter = if meter.is_undefined() {
            None
        } else {
            let function =
                |name: &str| js::function(&get(&meter, name), &format!("options.meter.{name}"));
            Some(JsMeter {
                add: function("add")?,
                record: function("record")?,
                failed: failed.clone(),
            })
        };
        Ok(Telemetry {
            tracer,
            meter,
            parent,
            failed,
        })
    }

    /// The story, recording through them: and what a telemetry function
    /// failed with, which its run rejects with.
    pub fn story(self, mut story: Story) -> (Story, Failed) {
        if let Some(tracer) = self.tracer {
            story = story.tracer(tracer);
        }
        if let Some(parent) = self.parent {
            story = story.continuing(parent);
        }
        if let Some(meter) = self.meter {
            story = story.meter(meter);
        }
        (story, self.failed)
    }

    /// The host, recording through them: and what a telemetry function
    /// failed with, which its operations fail with.
    pub fn host(self, mut host: HostBuilder) -> (HostBuilder, Failed) {
        if let Some(tracer) = self.tracer {
            host = host.tracer(tracer);
        }
        if let Some(parent) = self.parent {
            host = host.continuing(parent);
        }
        if let Some(meter) = self.meter {
            host = host.meter(meter);
        }
        (host, self.failed)
    }
}

/// A span's context for JavaScript: `{traceId, spanId, sampled}`, or
/// `undefined` without one (nothing records the run's spans).
pub fn context_js(context: Option<&SpanContext>) -> JsValue {
    context.map_or(JsValue::UNDEFINED, |context| {
        js::object(&[
            ("traceId", context.trace_id.as_str().into()),
            ("spanId", context.span_id.as_str().into()),
            ("sampled", context.sampled.into()),
        ])
    })
}

/// A span's context from JavaScript, `{traceId, spanId, sampled}`: what a
/// tracer's `start` answers, or what `fx.within` is given.
pub fn context_of(answer: &JsValue) -> Result<SpanContext, JsValue> {
    let what = "a span's context has a";
    let trace_id = js::string(&get(answer, "traceId"), &format!("{what} traceId"))?;
    let span_id = js::string(&get(answer, "spanId"), &format!("{what} spanId"))?;
    let sampled = get(answer, "sampled").as_bool().ok_or_else(|| {
        invalid(format!(
            "{what} sampled must be a boolean, not {}",
            js::describe(&get(answer, "sampled"))
        ))
    })?;
    Ok(SpanContext {
        trace_id: TraceId::new(trace_id),
        span_id: SpanId::new(span_id),
        sampled,
    })
}

fn kind(kind: SpanKind) -> &'static str {
    match kind {
        SpanKind::Internal => "internal",
        SpanKind::Server => "server",
        SpanKind::Client => "client",
        SpanKind::Producer => "producer",
        SpanKind::Consumer => "consumer",
    }
}

/// An attribute's value as OpenTelemetry's are in JavaScript: an integer is a
/// number, a list of strings an array.
fn value(value: &AttributeValue) -> Result<JsValue, JsValue> {
    Ok(match value {
        AttributeValue::String(text) => text.as_str().into(),
        AttributeValue::Int(n) => js::int(*n)?,
        AttributeValue::Float(n) => JsValue::from_f64(*n),
        AttributeValue::Bool(b) => JsValue::from_bool(*b),
        AttributeValue::Strings(texts) => texts
            .iter()
            .map(|text| JsValue::from_str(text))
            .collect::<Array>()
            .into(),
    })
}

/// Attributes as an object, by key, in the order they were set.
fn attributes(attributes: &Attributes) -> Result<JsValue, JsValue> {
    let object = Object::new();
    for (key, attribute) in attributes {
        let _ = Reflect::set(&object, &key.as_str().into(), &value(attribute)?);
    }
    Ok(object.into())
}

fn metric_attributes(attributes: &MetricAttributes) -> JsValue {
    let object = Object::new();
    for (key, text) in attributes {
        let _ = Reflect::set(&object, &key.as_str().into(), &text.as_str().into());
    }
    object.into()
}

/// How a span ended: `{_tag: "Success"}`, `{_tag: "Failure", error}`,
/// `{_tag: "Defect", defect}` or `{_tag: "Interrupted"}`.
fn exit(exit: &SpanExit) -> JsValue {
    match exit {
        SpanExit::Success => js::object(&[("_tag", "Success".into())]),
        SpanExit::Failure(error) => {
            js::object(&[("_tag", "Failure".into()), ("error", error.as_str().into())])
        }
        SpanExit::Defect(defect) => js::object(&[
            ("_tag", "Defect".into()),
            ("defect", defect.as_str().into()),
        ]),
        SpanExit::Interrupted => js::object(&[("_tag", "Interrupted".into())]),
    }
}

/// A tracer that forwards every span to JavaScript's.
struct JsTracer {
    start: Function,
    attribute: Function,
    event: Function,
    end: Function,
    failed: Failed,
}

impl Tracer for JsTracer {
    /// The context JavaScript minted. Once a telemetry function failed,
    /// nothing is forwarded to the tracer or the meter, and the run rejects
    /// with that error when this poll ends: `Driven::poll` reads it before
    /// the future's outcome. A span started meanwhile is not recorded (`None`),
    /// so the handlers this poll runs are given none.
    fn start(&self, span: SpanStart) -> Option<SpanContext> {
        let started = || {
            let links = (span.links.iter())
                .map(|link| {
                    Ok(js::object(&[
                        ("context", context_js(Some(&link.context))),
                        ("attributes", attributes(&link.attributes)?),
                    ]))
                })
                .collect::<Result<Array, JsValue>>()?;
            Ok(Array::of1(&js::object(&[
                ("name", span.name.to_string().into()),
                ("kind", kind(span.kind).into()),
                ("parent", context_js(span.parent.as_ref())),
                ("links", links.into()),
                ("attributes", attributes(&span.attributes)?),
                ("at", js::int(span.at.millis())?),
            ])))
        };
        let answer = self
            .failed
            .call("the tracer's start", &self.start, started)?;
        context_of(&answer)
            .map_err(|error| self.failed.set(error))
            .ok()
    }

    fn attribute(&self, span: &SpanContext, key: AttributeKey, attribute: AttributeValue) {
        self.failed
            .call("the tracer's attribute", &self.attribute, || {
                Ok(Array::of3(
                    &context_js(Some(span)),
                    &key.as_str().into(),
                    &value(&attribute)?,
                ))
            });
    }

    fn event(&self, span: &SpanContext, name: &str, when: Timestamp, event: Attributes) {
        self.failed.call("the tracer's event", &self.event, || {
            Ok(Array::of4(
                &context_js(Some(span)),
                &name.into(),
                &js::int(when.millis())?,
                &attributes(&event)?,
            ))
        });
    }

    fn end(&self, span: &SpanContext, when: Timestamp, ended: SpanExit) {
        self.failed.call("the tracer's end", &self.end, || {
            Ok(Array::of3(
                &context_js(Some(span)),
                &js::int(when.millis())?,
                &exit(&ended),
            ))
        });
    }
}

/// A meter that forwards every metric update to JavaScript's, by the
/// metric's name.
struct JsMeter {
    add: Function,
    record: Function,
    failed: Failed,
}

impl Meter for JsMeter {
    fn add(&self, counter: Counter, by: u64, attributes: MetricAttributes) {
        self.failed.call("the meter's add", &self.add, || {
            Ok(Array::of3(
                &counter.name().into(),
                &js::int(by)?,
                &metric_attributes(&attributes),
            ))
        });
    }

    fn record(&self, histogram: Histogram, observed: u64, attributes: MetricAttributes) {
        self.failed.call("the meter's record", &self.record, || {
            Ok(Array::of3(
                &histogram.name().into(),
                &js::int(observed)?,
                &metric_attributes(&attributes),
            ))
        });
    }
}

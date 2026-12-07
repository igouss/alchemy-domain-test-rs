//! A decision's callbacks: `decide` across the instances it reads, and `reply`.

use super::{services, snapshot, threw};
use crate::def::{DecisionDef, ModelDef};
use crate::js::{self, get, invalid};
use crate::telemetry;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::Cx;
use alchemy_domain_test::dynamic::{Fault, Name};
use js_sys::{Array, Object, Reflect};
use wasm_bindgen::JsValue;

/// A decision's `decide(reads, command, {now, commandId, services, span})` (`span`: the
/// decide span's context, as an aggregate's `decide` has it): `reads` has, under each name
/// its definition reads by, `{id, stream, state, version}` for the instance
/// `keyOf` gave (an array of them for an array of ids). It answers an array of
/// `{stream, event}`, each recorded on the instance with that stream, or a
/// rejection. What it answered, in order.
pub fn decide_across(
    def: &ModelDef,
    decision: usize,
    command: &Deciding<'_>,
    read: &[(Name, String, JsVal, u64)],
    cx: &Cx<'_>,
) -> Result<Result<Vec<Answered>, JsVal>, Fault> {
    let decision_def = &def.decisions[decision];
    let what = || format!("{}.decide", decision_def.name);
    let streams: Vec<String> = read
        .iter()
        .map(|(aggregate, id, _, _)| format!("{aggregate}/{id}"))
        .collect();
    let reads = (read.iter().zip(&streams))
        .map(|((_, id, state, version), stream)| {
            Ok(js::object(&[
                ("id", id.as_str().into()),
                ("stream", stream.as_str().into()),
                ("state", state.to_js()),
                ("version", js::int(*version)?),
            ]))
        })
        .collect::<Result<Vec<_>, JsValue>>()
        .map_err(js::fault)?;
    let reads = by_name(decision_def, command, |at| reads[at].clone());
    let context = js::object(&[
        ("now", js::int(cx.now().millis()).map_err(js::fault)?),
        ("commandId", cx.command_id().as_str().into()),
        ("services", services(def, |key| cx.service(key))),
        ("span", telemetry::context_js(cx.span())),
    ]);
    let decided = decision_def
        .decide
        .call3(
            &JsValue::UNDEFINED,
            &reads,
            &command.payload.to_js(),
            &context,
        )
        .map_err(|error| threw(&format!("{} threw", what()), &error))?;
    if !Array::is_array(&decided) {
        if decided.is_undefined() || decided.is_null() {
            return Err(js::fault(invalid(format!(
                "{} answered with {}: answer with an array of recorded events, or a rejection",
                what(),
                js::describe(&decided)
            ))));
        }
        return snapshot(&decided, what).map(Err);
    }
    let mut answered = Vec::new();
    for item in Array::from(&decided).iter() {
        let event = js::get(&item, "event");
        let stream = js::get(&item, "stream").as_string();
        answered.push(
            match stream
                .as_ref()
                .and_then(|stream| streams.iter().position(|s| s == stream))
            {
                Some(at) => Answered::On(at, snapshot(&event, what)?),
                // Not recorded on an instance it read: the library refuses it
                // (upstream's UnreadRecord), named as upstream names it,
                // `String(item._tag ?? item)`, of the event.
                None => Answered::Stray(
                    js::get(&event, "_tag")
                        .as_string()
                        .unwrap_or_else(|| js::describe(&event)),
                ),
            },
        );
    }
    Ok(Ok(answered))
}

/// One thing a decision's `decide` answered.
pub enum Answered {
    /// An event recorded on the instance at its place in what it read.
    On(usize, JsVal),
    /// Something not recorded on an instance it read, as upstream names it.
    Stray(String),
}

/// The command a decision decides, as its callbacks see it.
pub struct Deciding<'a> {
    pub payload: &'a JsVal,
    /// `(read, id)` for each id its `keyOf` gives, in the order `reads` names them.
    pub keys: Vec<(usize, String)>,
    /// Per read: whether `keyOf` gave it an array of ids.
    many: Vec<bool>,
}

impl<'a> Deciding<'a> {
    /// A decision's command, with the instances its `keyOf` names.
    pub fn of(def: &ModelDef, decision: usize, payload: &'a JsVal) -> Result<Deciding<'a>, Fault> {
        let def = &def.decisions[decision];
        let what = format!("{}.keyOf", def.name);
        let keys = def
            .key_of
            .call1(&JsValue::UNDEFINED, &payload.to_js())
            .map_err(|error| threw(&format!("{what} threw"), &error))?;
        let key =
            |id: &JsValue, name: &str| js::key(id, &format!("{what}.{name}")).map_err(js::fault);
        let mut found = Vec::new();
        let mut many = Vec::new();
        for (read, (name, _)) in def.reads.iter().enumerate() {
            let ids = get(&keys, name);
            many.push(Array::is_array(&ids));
            if Array::is_array(&ids) {
                for id in Array::from(&ids).iter() {
                    found.push((read, key(&id, name)?));
                }
            } else {
                found.push((read, key(&ids, name)?));
            }
        }
        Ok(Deciding {
            payload,
            keys: found,
            many,
        })
    }
}

/// An object with, under each name the decision reads by, `value(at)` for the
/// instance at `at` (an array of them for a name given an array of ids).
fn by_name(def: &DecisionDef, command: &Deciding<'_>, value: impl Fn(usize) -> JsValue) -> JsValue {
    let found = Object::new();
    for (read, (name, _)) in def.reads.iter().enumerate() {
        let values: Array = command
            .keys
            .iter()
            .enumerate()
            .filter(|(_, (of, _))| *of == read)
            .map(|(at, _)| value(at))
            .collect();
        let entry = if command.many.get(read).copied().unwrap_or(false) {
            values.into()
        } else {
            values.get(0)
        };
        let _ = Reflect::set(&found, &name.into(), &entry);
    }
    found.into()
}

/// A decision's `reply(states, events)`: each instance's state after the
/// events, under its name, and every event in the order recorded.
pub fn decision_reply(
    def: &ModelDef,
    decision: usize,
    command: &Deciding<'_>,
    states: &[JsVal],
    events: &[JsVal],
) -> Result<JsVal, Fault> {
    let decision_def = &def.decisions[decision];
    let what = || format!("{}.reply", decision_def.name);
    let Some(reply) = &decision_def.reply else {
        return Ok(JsVal::undefined());
    };
    let states = by_name(decision_def, command, |at| states[at].to_js());
    let events: Array = events.iter().map(JsVal::to_js).collect();
    match reply.call2(&JsValue::UNDEFINED, &states, &events) {
        Ok(value) => snapshot(&value, what),
        Err(error) => Err(threw(&format!("{} threw", what()), &error)),
    }
}

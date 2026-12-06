//! The shapes values take as they cross between the runtime and JavaScript,
//! shared by what a handler asks for through its `Fx` and by the host: a
//! command's receipt, a cancelled schedule's error, a rewrite's and a
//! compaction's outcome, a saga run's status, a query's answer, and the
//! options a call gives (services, a page, when a command is due).

use crate::js::{self, get, invalid};
use crate::value::{JsVal, Thrown, js_of};
use alchemy_domain_test::aggregate::{CommandIdReused, Commit, Receipt};
use alchemy_domain_test::dynamic::{Fault, Val};
use alchemy_domain_test::effects::{Due, ScheduleReceipt, UnscheduleError};
use alchemy_domain_test::message::Defect;
use alchemy_domain_test::query::{Page, PageOptions};
use alchemy_domain_test::rewrite::{
    CompactReceipt, CompactionLossy, InvariantBroken, RewriteOptions, RewriteReceipt,
};
use alchemy_domain_test::saga::SagaStatus;
use alchemy_domain_test::time::Timestamp;
use js_sys::{Array, Object};
use std::time::Duration;
use wasm_bindgen::{JsCast, JsValue};

/// `{ok: true, value}`.
pub fn ok(value: JsValue) -> JsValue {
    js::object(&[("ok", true.into()), ("value", value)])
}

/// `{ok: true}`: done, with nothing to answer.
pub fn done() -> JsValue {
    js::object(&[("ok", true.into())])
}

/// `{ok: false, error}`.
pub fn failed(error: JsValue) -> JsValue {
    js::object(&[("ok", false.into()), ("error", error)])
}

/// Upstream's `CommandIdReused`: `{_tag: "CommandIdReused", commandId}`.
pub fn reused(reused: CommandIdReused) -> JsValue {
    js::object(&[
        ("_tag", "CommandIdReused".into()),
        ("commandId", reused.command_id.into()),
    ])
}

/// A value the runtime hands back, for JavaScript.
///
/// # Errors
/// The value is not one the binding gave the runtime.
pub fn js(value: &Val) -> Result<JsValue, JsValue> {
    js_of(value, "a value")
        .map(JsVal::to_js)
        .map_err(|fault| js::error_of(&fault))
}

/// `{ok: true, value}` or `{ok: false, error}`, for JavaScript.
///
/// # Errors
/// As [`js`].
pub fn settled(result: Result<Val, Val>) -> Result<JsValue, JsValue> {
    Ok(match result {
        Ok(value) => ok(js(&value)?),
        Err(error) => failed(js(&error)?),
    })
}

/// A send's answer: `{ok: true, value: reply, stream, version, events,
/// commits}`, upstream's receipt (whose `stream` and `version` are those
/// of the first stream it committed to, Model.ts), or `{ok: false, error:
/// rejection}`.
///
/// # Errors
/// As [`js`].
pub fn receipt(sent: Result<Receipt<Val>, Val>) -> Result<JsValue, JsValue> {
    let receipt = match sent {
        Ok(receipt) => receipt,
        Err(rejection) => return Ok(failed(js(&rejection)?)),
    };
    let commit = |commit: &Commit| {
        Ok(js::object(&[
            ("stream", commit.stream.to_string().into()),
            ("version", js::int(commit.version)?),
        ]))
    };
    let first = receipt.commits.first();
    let events = (receipt.events.iter())
        .map(js)
        .collect::<Result<Array, JsValue>>()?;
    Ok(js::object(&[
        ("ok", true.into()),
        ("value", js(&receipt.reply)?),
        (
            "stream",
            first
                .map_or_else(String::new, |c| c.stream.to_string())
                .into(),
        ),
        ("version", js::int(first.map_or(0, |c| c.version))?),
        ("events", events.into()),
        (
            "commits",
            (receipt.commits.iter())
                .map(commit)
                .collect::<Result<Array, JsValue>>()?
                .into(),
        ),
    ]))
}

/// A cancelled schedule's outcome: `{ok: true}`, or `{ok: false, error:
/// {_tag, aggregate, id, commandId}}` with upstream's tag (`AlreadyExecuted`,
/// `AlreadyCancelled` or `NotScheduled`).
pub fn unscheduled(result: Result<(), UnscheduleError>) -> JsValue {
    match result {
        Ok(()) => done(),
        Err(error) => failed(js::object(&[
            ("_tag", error.kind.tag().into()),
            ("aggregate", error.stream.name().into()),
            ("id", error.stream.key().into()),
            ("commandId", error.command_id.into()),
        ])),
    }
}

/// A scheduled command's receipt: `{commandId, at}`.
///
/// # Errors
/// As [`js::int`].
pub fn schedule_receipt(receipt: ScheduleReceipt) -> Result<JsValue, JsValue> {
    Ok(js::object(&[
        ("commandId", receipt.command_id.into()),
        ("at", js::int(receipt.at.millis())?),
    ]))
}

/// A rewrite's receipt: `{stream, aggregate, id, rewriteId, changed}`.
///
/// # Errors
/// As [`js::int`].
pub fn rewrite_receipt(receipt: &RewriteReceipt) -> Result<JsValue, JsValue> {
    Ok(js::object(&[
        ("stream", receipt.stream.to_string().into()),
        ("aggregate", receipt.stream.origin().name().as_str().into()),
        ("id", receipt.stream.key().into()),
        ("rewriteId", receipt.rewrite_id.as_str().into()),
        ("changed", js::int(receipt.changed)?),
    ]))
}

/// `{_tag: "InvariantBroken", aggregate, id, rewrite, invariant}`.
pub fn invariant_broken(broken: &InvariantBroken) -> JsValue {
    js::object(&[
        ("_tag", "InvariantBroken".into()),
        ("aggregate", broken.aggregate.as_str().into()),
        ("id", broken.id.as_str().into()),
        ("rewrite", broken.rewrite.as_str().into()),
        ("invariant", broken.invariant.as_str().into()),
    ])
}

/// A compaction's receipt: `{stream, version, compacted}`.
///
/// # Errors
/// As [`js::int`].
pub fn compact_receipt(receipt: &CompactReceipt) -> Result<JsValue, JsValue> {
    Ok(js::object(&[
        ("stream", receipt.stream.to_string().into()),
        ("version", js::int(receipt.version)?),
        ("compacted", js::int(receipt.compacted)?),
    ]))
}

/// `{_tag: "CompactionLossy", aggregate, id, compaction}`.
pub fn compaction_lossy(lossy: &CompactionLossy) -> JsValue {
    js::object(&[
        ("_tag", "CompactionLossy".into()),
        ("aggregate", lossy.aggregate.as_str().into()),
        ("id", lossy.id.as_str().into()),
        ("compaction", lossy.compaction.as_str().into()),
    ])
}

/// A saga run's status as upstream's `Saga.Status`: `{_tag: "NotStarted" |
/// "Running" | "Interrupted"}`, `{_tag: "Completed", result}`, `{_tag: "Rejected",
/// rejection}` or `{_tag: "Died", defect}` (the value the run died with, as
/// it was thrown; the defect's text when it died with none).
///
/// # Errors
/// As [`js`].
pub fn saga_status(status: SagaStatus<Val, Val>) -> Result<JsValue, JsValue> {
    Ok(match status {
        SagaStatus::NotStarted => js::object(&[("_tag", "NotStarted".into())]),
        SagaStatus::Running => js::object(&[("_tag", "Running".into())]),
        SagaStatus::Interrupted => js::object(&[("_tag", "Interrupted".into())]),
        SagaStatus::Completed(result) => {
            js::object(&[("_tag", "Completed".into()), ("result", js(&result)?)])
        }
        SagaStatus::Rejected(rejection) => {
            js::object(&[("_tag", "Rejected".into()), ("rejection", js(&rejection)?)])
        }
        SagaStatus::Died(defect) => {
            js::object(&[("_tag", "Died".into()), ("defect", self::defect(&defect))])
        }
    })
}

/// A defect as upstream holds it: the value it died with, as it was thrown,
/// or its text when it died with none (a defect of the runtime's own).
pub fn defect(defect: &Defect) -> JsValue {
    defect
        .value::<Thrown>()
        .map_or_else(|| defect.message().into(), |thrown| thrown.value().clone())
}

/// A query's answer, as its handler gave it: a paged query's page as
/// `{entries, cursor}` (`cursor` a string or `null`).
///
/// # Errors
/// The answer is not one the binding gave the runtime.
pub fn answer(answer: &Val, paged: bool) -> Result<JsValue, Fault> {
    let given = if paged {
        answer.downcast_ref::<Page<JsVal>>().map(|page| {
            let entries: Array = page.entries.iter().map(JsVal::to_js).collect();
            let cursor = page.cursor.as_deref().map_or(JsValue::NULL, JsValue::from);
            js::object(&[("entries", entries.into()), ("cursor", cursor)])
        })
    } else {
        answer.downcast_ref::<JsVal>().map(JsVal::to_js)
    };
    given.ok_or_else(|| Fault::new(format!("the answer is not a JavaScript value: {answer:?}")))
}

/// The page a query is asked for: `{after, take}`, either optional, `take`
/// any number (rounded down; `NaN` is the default size, an infinity the
/// largest or smallest); no page at all for `undefined` or `null`.
///
/// # Errors
/// `INVALID`: `after` is not a string, or `take` not a number.
pub fn page(page: &JsValue, what: &str) -> Result<PageOptions, JsValue> {
    let mut options = PageOptions::new();
    if page.is_undefined() || page.is_null() {
        return Ok(options);
    }
    let after = get(page, "after");
    if !after.is_undefined() {
        options = options.after(js::string(&after, &format!("{what}.after"))?);
    }
    let take = get(page, "take");
    if !take.is_undefined() {
        let Some(take) = take.as_f64() else {
            return Err(invalid(format!(
                "{what}.take must be a number, not {}",
                js::describe(&take)
            )));
        };
        if !take.is_nan() {
            options = options.take(js::page_size(take, &format!("{what}.take"))?.into());
        }
    }
    Ok(options)
}

/// Services given with a call, by key: `{key: value}`, or nothing.
pub type Provided = Vec<(String, JsVal)>;

/// The services given with a call: `{key: value}`, or nothing.
///
/// # Errors
/// `INVALID`: not an object, or a value that is not JSON data.
pub fn services(services: &JsValue, what: &str) -> Result<Provided, JsValue> {
    if services.is_undefined() || services.is_null() {
        return Ok(Vec::new());
    }
    let Some(object) = services.dyn_ref::<Object>() else {
        return Err(invalid(format!("{what} are an object of them by key")));
    };
    Object::entries(object)
        .iter()
        .map(|entry| {
            let entry = Array::from(&entry);
            Ok((
                js::string(&entry.get(0), "a service's key")?,
                JsVal::from_js(&entry.get(1))?,
            ))
        })
        .collect()
}

/// A rewrite's options (upstream's `Rewrite.Options`): `{rewriteId}`, the id
/// the caller names the run by on its instance, or none (`undefined`) to
/// have the runtime derive one.
///
/// # Errors
/// `INVALID`: a `rewriteId` that is not a string.
pub fn rewrite_options(options: &JsValue, what: &str) -> Result<RewriteOptions, JsValue> {
    Ok(RewriteOptions {
        rewrite_id: js::optional_string(
            &get(options, "rewriteId"),
            &format!("{what}'s rewriteId"),
        )?,
    })
}

/// When a scheduled command is due: `{at: millis}` or `{after: millis}`,
/// with an optional `commandId` it is scheduled under.
///
/// # Errors
/// `INVALID`: neither or both of `at` and `after`, or one of the wrong shape.
pub fn due(when: &JsValue, what: &str) -> Result<Due, JsValue> {
    let at = get(when, "at");
    let after = get(when, "after");
    let due = match (at.is_undefined(), after.is_undefined()) {
        (false, true) => Due::at(Timestamp::from_millis(js::nearest(
            &at,
            &format!("{what}'s at"),
        )?)),
        (true, false) => Due::after(Duration::from_millis(js::millis(
            &after,
            &format!("{what}'s after"),
        )?)),
        _ => {
            return Err(invalid(format!(
                "{what} takes {{at: millis}} or {{after: millis}}"
            )));
        }
    };
    let id = js::optional_string(&get(when, "commandId"), &format!("{what}'s commandId"))?;
    Ok(match id {
        Some(id) => due.id(id),
        None => due,
    })
}

/// A time: epoch milliseconds, or an RFC 3339 string (as a `Clock` step's).
///
/// # Errors
/// `INVALID`: neither.
pub fn time(at: &JsValue, what: &str) -> Result<Timestamp, JsValue> {
    if let Some(text) = at.as_string() {
        return Timestamp::parse(&text)
            .ok_or_else(|| invalid(format!("{what} is not an RFC 3339 time: {text}")));
    }
    Ok(Timestamp::from_millis(js::nearest(at, what)?))
}

use super::{WireDriver, WireTransport};
use crate::prelude::*;
use crate::query::{Page, PageOptions, Query};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::future::ready;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]
struct Caller(String);
impl RequestContext for Caller {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message, Command)]
#[command(context = Caller, rejection = NotAllowed, reply = i64)]
struct Add {
    delta: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message)]
struct NotAllowed;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Message, Command)]
struct Reset;

#[derive(Debug, Query)]
#[query(output = i64)]
struct Current;

#[derive(Debug, Query)]
#[query(rows = String)]
struct Log;

#[derive(Default)]
struct MockTransport {
    total: i64,
    entries: Vec<String>,
    now_millis: i64,
}

impl WireTransport for MockTransport {
    type Config = ();

    fn start((): &()) -> impl std::future::Future<Output = Result<Self, Defect>> {
        ready(Ok(Self::default()))
    }

    fn call(
        &mut self,
        request: &[u8],
    ) -> impl std::future::Future<Output = Result<Vec<u8>, Defect>> {
        let value: Value = match serde_json::from_slice(request) {
            Ok(v) => v,
            Err(err) => return ready(Err(Defect::new(err.to_string()))),
        };
        let kind = value.get("kind").and_then(Value::as_str).unwrap_or("");
        let response = match kind {
            "command" => match value.get("name").and_then(Value::as_str).unwrap_or("") {
                "Add" => {
                    let caller = value.get("context").and_then(Value::as_str).unwrap_or("");
                    if caller == "admin" {
                        let delta = value
                            .get("payload")
                            .and_then(|p| p.get("delta"))
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                        self.total += delta;
                        self.entries.push(format!("{}:{delta}", self.now_millis));
                        json!({ "status": "ok", "value": self.total })
                    } else {
                        json!({ "status": "rejected", "value": null })
                    }
                }
                "Reset" => {
                    self.total = 0;
                    self.entries.clear();
                    json!({ "status": "ok" })
                }
                other => {
                    json!({ "status": "defect", "value": format!("unknown command {other}") })
                }
            },
            "query" => match value.get("name").and_then(Value::as_str).unwrap_or("") {
                "Current" => json!({ "status": "ok", "value": self.total }),
                "Log" => {
                    let take = value
                        .get("page")
                        .and_then(|p| p.get("take"))
                        .and_then(Value::as_u64)
                        .map_or(self.entries.len(), |n| usize::try_from(n).unwrap_or(usize::MAX));
                    let entries: Vec<String> = self.entries.iter().take(take).cloned().collect();
                    let cursor = (entries.len() < self.entries.len())
                        .then(|| entries.last().cloned())
                        .flatten();
                    json!({ "status": "ok", "value": Page { entries, cursor } })
                }
                other => {
                    json!({ "status": "defect", "value": format!("unknown query {other}") })
                }
            },
            "set_clock" => {
                self.now_millis = value.get("millis").and_then(Value::as_i64).unwrap_or(0);
                json!({ "status": "ok" })
            }
            "advance" => {
                let delta = value.get("millis").and_then(Value::as_i64).unwrap_or(0);
                self.now_millis += delta;
                json!({ "status": "ok" })
            }
            other => json!({ "status": "defect", "value": format!("unknown kind {other}") }),
        };
        ready(serde_json::to_vec(&response).map_err(|err| Defect::new(err.to_string())))
    }
}

#[test]
fn wire_driver_runs_commands_contexts_queries_pages_and_clock() {
    let driver = WireDriver::<MockTransport>::new(())
        .command::<Add>()
        .infallible_command::<Reset>()
        .query(Current)
        .query(Log);

    Story::new()
        .clock("2026-01-01T00:00:00Z")
        .provide(Caller("guest".into()))
        .when(Add { delta: 5 })
        .rejected(NotAllowed)
        .provide(Caller("admin".into()))
        .when(Add { delta: 10 })
        .replied(10)
        .advance(Duration::from_secs(60))
        .when(Add { delta: 20 })
        .replied(30)
        .query(Current, (), 30)
        .query_page(
            Log,
            (),
            PageOptions::new().take(1),
            Page {
                entries: vec!["1767225600000:10".to_string()],
                cursor: Some("1767225600000:10".to_string()),
            },
        )
        .when(Reset)
        .replied(())
        .query(Current, (), 0)
        .check_on(&driver);
}

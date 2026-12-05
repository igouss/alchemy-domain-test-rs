//! Values as a story compares and prints them: as JSON.

use serde::Serialize;
use serde::de::{Deserialize, Deserializer, Error as _};
use serde::ser::Serializer;
use serde_json::Value;
use std::any::Any;
use std::fmt::Debug;
use std::rc::Rc;

/// Anything a model records, sends or answers with: an event, a command, a
/// rejection, a reply, a state. Implemented for every type that is
/// `Serialize + DeserializeOwned + Clone + Debug`.
///
/// A story compares messages by their JSON, and names them by their tag: an
/// enum's variant, a `_tag` or `type` field, or else the type's name.
pub trait Message: Serialize + serde::de::DeserializeOwned + Clone + Debug + 'static {}
impl<T> Message for T where T: Serialize + serde::de::DeserializeOwned + Clone + Debug + 'static {}

/// The rejection of a command that is never refused, and the error of an
/// operation that never fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Never {}

impl Serialize for Never {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        match *self {}
    }
}
impl<'de> Deserialize<'de> for Never {
    fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Err(D::Error::custom("Never has no values"))
    }
}

pub(crate) fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value)
        .unwrap_or_else(|error| panic!("{} has no JSON form: {error}", std::any::type_name::<T>()))
}

/// A value as JSON, taking it.
pub(crate) fn into_json<T: Serialize>(value: T) -> Value {
    serde_json::to_value(value)
        .unwrap_or_else(|error| panic!("{} has no JSON form: {error}", std::any::type_name::<T>()))
}

/// The last segment of a type's path, without its generics.
pub(crate) fn short_type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    let head = full.split('<').next().unwrap_or(full);
    head.rsplit("::").next().unwrap_or(head)
}

fn starts_upper(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// A message's tag: its enum variant, its `_tag` or `type` field, or its type's name.
pub(crate) fn tag_for<T>(json: &Value) -> String {
    match json {
        Value::String(s) if starts_upper(s) => s.clone(),
        Value::Object(map) => {
            for field in ["_tag", "type"] {
                if let Some(Value::String(tag)) = map.get(field) {
                    return tag.clone();
                }
            }
            match map.keys().next() {
                Some(key) if map.len() == 1 && starts_upper(key) => key.clone(),
                _ => short_type_name::<T>().to_string(),
            }
        }
        _ => short_type_name::<T>().to_string(),
    }
}

/// A message with its type erased: what a step keeps of an event or a command.
#[derive(Clone)]
pub(crate) struct Erased {
    pub tag: String,
    pub json: Value,
    pub any: Rc<dyn Any>,
}

impl Erased {
    pub fn of<T: Message>(value: &T) -> Erased {
        let json = to_json(value);
        Erased {
            tag: tag_for::<T>(&json),
            json,
            any: Rc::new(value.clone()),
        }
    }
    /// Like [`of`](Self::of), taking the value.
    pub fn owned<T: Message>(value: T) -> Erased {
        let json = to_json(&value);
        Erased {
            tag: tag_for::<T>(&json),
            json,
            any: Rc::new(value),
        }
    }
    pub fn brief(&self) -> String {
        brief_message(&self.tag, &self.json)
    }
}

/// JSON on one line, for a failure message.
pub(crate) fn show(value: &Value) -> String {
    value.to_string()
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        let mut out: String = text.chars().take(max - 1).collect();
        out.push('…');
        out
    } else {
        text.to_string()
    }
}

/// A short, one-line form of a value: `{ field: value }`, nested values elided.
pub(crate) fn brief(value: &Value, depth: usize) -> String {
    match value {
        Value::String(s) => Value::String(clip(s, 24)).to_string(),
        Value::Array(items) => {
            if depth > 0 {
                format!("[{}]", items.len())
            } else {
                format!(
                    "[{}]",
                    items
                        .iter()
                        .map(|v| brief(v, 1))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
        Value::Object(map) => {
            let tag = ["_tag", "type"]
                .iter()
                .find_map(|f| map.get(*f).and_then(Value::as_str));
            if depth > 1 {
                return tag.unwrap_or("{…}").to_string();
            }
            let fields: Vec<String> = map
                .iter()
                .filter(|(key, _)| tag.is_none() || (*key != "_tag" && *key != "type"))
                .map(|(key, v)| format!("{key}: {}", brief(v, depth + 1)))
                .collect();
            match (tag, fields.is_empty()) {
                (Some(tag), true) => tag.to_string(),
                (Some(tag), false) => format!("{tag} {{ {} }}", fields.join(", ")),
                (None, true) => "{}".to_string(),
                (None, false) => format!("{{ {} }}", fields.join(", ")),
            }
        }
        other => other.to_string(),
    }
}

/// A tagged message in a short form: `Tag { field: value }`.
pub(crate) fn brief_message(tag: &str, json: &Value) -> String {
    let body = match json {
        Value::String(s) if s == tag => None,
        Value::Object(map) if map.len() == 1 && map.contains_key(tag) => map.get(tag),
        other => Some(other),
    };
    match body {
        None | Some(Value::Null) => tag.to_string(),
        Some(Value::Object(map)) => {
            let fields: Vec<String> = map
                .iter()
                .filter(|(key, _)| *key != "_tag" && *key != "type")
                .map(|(key, v)| format!("{key}: {}", brief(v, 1)))
                .collect();
            if fields.is_empty() {
                tag.to_string()
            } else {
                format!("{tag} {{ {} }}", fields.join(", "))
            }
        }
        Some(other) => format!("{tag}({})", brief(other, 1)),
    }
}

pub(crate) fn summarize(value: &Value) -> String {
    clip(&brief(value, 0), 80)
}

pub(crate) fn summarize_all(items: &[String], none: &str) -> String {
    if items.is_empty() {
        none.to_string()
    } else {
        clip(&items.join(", "), 80)
    }
}

/// Whether `actual` holds everything `expected` says: objects are compared
/// field by field, on the fields `expected` has; anything else must be equal.
pub(crate) fn partial(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => e
            .iter()
            .all(|(key, v)| a.get(key).is_some_and(|other| partial(v, other))),
        (Value::Object(_), _) => false,
        _ => expected == actual,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Clone, Debug, Serialize, Deserialize)]
    enum Happened {
        Opened,
        Deposited { amount: i64 },
    }
    #[derive(Clone, Debug, Serialize, Deserialize)]
    struct Deposit {
        account_id: String,
    }

    #[test]
    fn tags_and_briefs() {
        assert_eq!(Erased::of(&Happened::Opened).brief(), "Opened");
        assert_eq!(
            Erased::of(&Happened::Deposited { amount: 5 }).brief(),
            "Deposited { amount: 5 }"
        );
        assert_eq!(
            Erased::of(&Deposit {
                account_id: "a".into()
            })
            .brief(),
            "Deposit { account_id: \"a\" }"
        );
    }

    #[test]
    fn partial_matches_fields() {
        assert!(partial(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
        assert!(!partial(&json!({"a": 2}), &json!({"a": 1, "b": 2})));
        assert!(!partial(&json!({"a": [1]}), &json!({"a": [1, 2]})));
    }
}

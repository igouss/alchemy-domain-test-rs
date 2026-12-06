//! Values as the runtime keeps them: JSON, compared as JSON, shown tag first.

use crate::def::Route;
use crate::js;
use crate::sealed;
use alchemy_domain_test::dynamic::{Fault, Name, Val};
use alchemy_domain_test::message::{Defect, Message};
use alchemy_domain_test::vault::Seal;
use std::fmt;
use std::rc::Rc;
use wasm_bindgen::JsValue;

/// A JavaScript value, kept as its JSON text. Two values are equal when their
/// JSON is, as upstream compares values (`show(a) === show(b)`). Callbacks get
/// a fresh copy each time, so they cannot change a kept value.
///
/// `Debug` writes it as upstream's reports do: `{:?}` as JSON (upstream's
/// `show`), `{:#?}` in brief (`Incremented { by: 3 }`, upstream's `brief`),
/// which is also how the runtime reads its tag. A redacted part
/// (`{"~redacted": value}`) is written `<redacted>` either way, and compared
/// by its value.
#[derive(Clone)]
pub struct JsVal {
    /// The JSON text; empty for `undefined`.
    json: Rc<str>,
    shown: Rc<str>,
    brief: Rc<str>,
    tag: Option<Rc<str>>,
    /// The subject of the first sealed value in it still plain (upstream's
    /// `findPlain`), found as it is snapshot.
    plain: Option<Rc<str>>,
}

impl JsVal {
    /// Snapshot a value.
    ///
    /// # Errors
    /// When the value is not JSON data (a `BigInt`, a cycle, a function).
    pub fn from_js(value: &JsValue) -> Result<JsVal, JsValue> {
        let parts = js::snapshot(value)?;
        let text = |at: u32| parts.get(at).as_string().unwrap_or_default();
        let json = text(0);
        Ok(JsVal {
            plain: sealed::find_plain(&json).map(Into::into),
            json: json.into(),
            shown: text(1).into(),
            brief: text(2).into(),
            tag: parts.get(3).as_string().map(Into::into),
        })
    }

    pub fn undefined() -> JsVal {
        JsVal {
            json: "".into(),
            shown: "undefined".into(),
            brief: "undefined".into(),
            tag: None,
            plain: None,
        }
    }

    pub fn null() -> JsVal {
        JsVal {
            json: "null".into(),
            shown: "null".into(),
            brief: "null".into(),
            tag: None,
            plain: None,
        }
    }

    /// A fresh copy of the value.
    pub fn to_js(&self) -> JsValue {
        js::revive(&self.json)
    }

    pub fn json(&self) -> &str {
        &self.json
    }

    /// The value's `_tag`, when it is an object that has a string one.
    pub fn tag(&self) -> Option<&str> {
        self.tag.as_deref()
    }
}

/// A value's tag is its `_tag`; upstream writes a value that has none as
/// `undefined`. Its sealed values are upstream's `{subject, box}`, found
/// and sealed wherever they are in it, as upstream's `settle` does.
impl Message for JsVal {
    fn tag(&self) -> &str {
        self.tag.as_deref().unwrap_or("undefined")
    }
    fn seal(&mut self, seal: &mut Seal) {
        if self.plain.is_some() {
            *self = sealed::seal_all(self, seal);
        }
    }
    fn unsealed(&self) -> Option<&str> {
        self.plain.as_deref()
    }
}

impl PartialEq for JsVal {
    fn eq(&self, other: &Self) -> bool {
        self.json == other.json
    }
}

impl fmt::Debug for JsVal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            f.write_str(&self.brief)
        } else {
            f.write_str(&self.shown)
        }
    }
}

/// A command as the binding sends it: its name (its `_tag`), the value
/// JavaScript gave, and where it goes, which its `keyOf` said as it was
/// sent. It is written and compared as the value.
#[derive(Clone)]
pub struct JsCommand {
    pub name: Name,
    pub payload: JsVal,
    pub route: Route,
}

/// A command's tag is its name: what decides it is found by it. What it
/// carries is its payload.
impl Message for JsCommand {
    fn tag(&self) -> &str {
        &self.name
    }
    fn seal(&mut self, seal: &mut Seal) {
        self.payload.seal(seal);
    }
    fn unsealed(&self) -> Option<&str> {
        self.payload.unsealed()
    }
}

impl PartialEq for JsCommand {
    fn eq(&self, other: &Self) -> bool {
        self.payload == other.payload
    }
}

impl fmt::Debug for JsCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.payload.fmt(f)
    }
}

/// A value the runtime hands back, as the binding gave it: every value it
/// gives is a `JsVal`, so another is a fault of the binding.
///
/// # Errors
/// The value is not a `JsVal`.
pub fn js_of<'a>(value: &'a Val, what: &str) -> Result<&'a JsVal, Fault> {
    value
        .downcast_ref::<JsVal>()
        .ok_or_else(|| Fault::new(format!("{what} is not a JavaScript value: {value:?}")))
}

/// A command the runtime hands back, as the binding sent it.
///
/// # Errors
/// The value is not a `JsCommand`.
pub fn command_of(value: &Val) -> Result<&JsCommand, Fault> {
    value
        .downcast_ref::<JsCommand>()
        .ok_or_else(|| Fault::new(format!("a command is not a JavaScript command: {value:?}")))
}

/// What JavaScript code died with, as it threw it (upstream's defect): the
/// value itself, not a copy, so a handler reading a dead run's status gets it
/// back as upstream's does. Two are equal when they read the same, as
/// upstream compares `String(defect)`.
#[derive(Clone)]
pub struct Thrown(JsValue);

impl Thrown {
    /// The defect `error` is: it says `String(error)`, and carries `error`.
    pub fn defect(error: JsValue) -> Defect {
        Defect::with_value(js::describe(&error), Thrown(error))
    }

    /// The value thrown.
    pub fn value(&self) -> &JsValue {
        &self.0
    }
}

impl fmt::Debug for Thrown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&js::describe(&self.0))
    }
}

impl PartialEq for Thrown {
    fn eq(&self, other: &Thrown) -> bool {
        js::describe(&self.0) == js::describe(&other.0)
    }
}

/// A defect holds nothing the vault seals.
impl Message for Thrown {
    fn tag(&self) -> &'static str {
        "Defect"
    }
    fn seal(&mut self, _: &mut Seal) {}
    fn unsealed(&self) -> Option<&str> {
        None
    }
}

//! `#[derive(Message)]`: a message's tag, and its visit of every field for
//! the sealed values it holds.

use crate::read::{Body, Item, Shape, unraw};
use crate::{MESSAGE, SEAL, VARIANT_TAGS};
use std::fmt::Write as _;

/// `Message`: the tag is the struct's name, or the variant's; and for an
/// enum, `VariantTags`, whose `TAGS` the tag is read from.
pub(crate) fn message(item: &Item) -> String {
    let (tag, variant_tags) = match &item.shape {
        Shape::Struct(_) => (format!("{:?}", unraw(&item.name)), String::new()),
        Shape::Enum(variants) => {
            let arms: Vec<String> = variants
                .iter()
                .enumerate()
                .map(|(at, v)| {
                    let pattern = match v.body {
                        Body::Named(_) => format!("Self::{} {{ .. }}", v.name),
                        Body::Tuple(_) => format!("Self::{}(..)", v.name),
                        Body::Unit => format!("Self::{}", v.name),
                    };
                    format!("{pattern} => <Self as {VARIANT_TAGS}>::TAGS[{at}],")
                })
                .collect();
            let tags: Vec<String> = variants
                .iter()
                .map(|v| format!("{:?}", unraw(&v.name)))
                .collect();
            let tag = if variants.is_empty() {
                "match *self {}".to_string()
            } else {
                format!("match self {{ {} }}", arms.join(" "))
            };
            let variant_tags = format!(
                "{} {{ const TAGS: &'static [&'static str] = &[{}]; }}",
                item.header(VARIANT_TAGS, MESSAGE),
                tags.join(", ")
            );
            (tag, variant_tags)
        }
    };
    let (seal, unsealed) = visits(&item.shape);
    format!(
        "{} {{ fn tag(&self) -> &str {{ {tag} }} {seal} {unsealed} }} {variant_tags}",
        item.header(MESSAGE, MESSAGE)
    )
}

/// `Message::seal` and `Message::unsealed`: each field of the struct, or of
/// the variant it is, handed on in order.
fn visits(shape: &Shape) -> (String, String) {
    let seal_of = |fields: &[String]| {
        fields.iter().fold(String::new(), |mut code, field| {
            let _ = write!(code, "{MESSAGE}::seal({field}, seal);");
            code
        })
    };
    let unsealed_of = |fields: &[String]| match fields.split_first() {
        None => "::core::option::Option::None".to_string(),
        Some((first, rest)) => {
            let mut code = format!("{MESSAGE}::unsealed({first})");
            for field in rest {
                let _ = write!(code, ".or_else(move || {MESSAGE}::unsealed({field}))");
            }
            code
        }
    };
    let (seal, unsealed, any) = match shape {
        Shape::Struct(body) => match binding("Self", body) {
            (_, fields) if fields.is_empty() => (String::new(), unsealed_of(&fields), false),
            (pattern, fields) => (
                format!("let {pattern} = self; {}", seal_of(&fields)),
                format!("let {pattern} = self; {}", unsealed_of(&fields)),
                true,
            ),
        },
        Shape::Enum(variants) if variants.is_empty() => (
            "match *self {}".to_string(),
            "match *self {}".to_string(),
            false,
        ),
        Shape::Enum(variants) => {
            let mut seal = String::new();
            let mut unsealed = String::new();
            let mut any = false;
            for variant in variants {
                let (pattern, fields) = binding(&format!("Self::{}", variant.name), &variant.body);
                any |= !fields.is_empty();
                let _ = write!(seal, "{pattern} => {{ {} }}", seal_of(&fields));
                let _ = write!(unsealed, "{pattern} => {{ {} }}", unsealed_of(&fields));
            }
            (
                format!("match self {{ {seal} }}"),
                format!("match self {{ {unsealed} }}"),
                any,
            )
        }
    };
    let seal_param = if any { "seal" } else { "_" };
    (
        format!("fn seal(&mut self, {seal_param}: &mut {SEAL}) {{ {seal} }}"),
        format!("fn unsealed(&self) -> ::core::option::Option<&str> {{ {unsealed} }}"),
    )
}

/// A pattern for `path` that binds each field of `body` to a local of its
/// own (`__field0`, ..), and those locals in order.
pub(crate) fn binding(path: &str, body: &Body) -> (String, Vec<String>) {
    let local = |index: usize| format!("__field{index}");
    match body {
        Body::Unit => (path.to_string(), Vec::new()),
        Body::Named(fields) => {
            let locals: Vec<String> = (0..fields.len()).map(local).collect();
            let parts: Vec<String> = fields
                .iter()
                .zip(&locals)
                .map(|(field, local)| {
                    format!("{}: {local}", field.name.as_deref().unwrap_or_default())
                })
                .collect();
            (format!("{path} {{ {} }}", parts.join(", ")), locals)
        }
        Body::Tuple(fields) => {
            let locals: Vec<String> = (0..fields.len()).map(local).collect();
            (format!("{path}({})", locals.join(", ")), locals)
        }
    }
}

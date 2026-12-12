//! `#[derive(Symbolic)]`: a fresh value of a struct is each field fresh, of
//! an enum each variant explored with fresh fields; a value is allowed when
//! each field is what `fresh` assumes of it.

use crate::read::{Body, Field, Item, Shape, unraw};
use crate::{ASSUME, CHOOSE, SYMBOLIC};
use std::fmt::Write as _;

/// `Symbolic`: a struct's fields fresh, an enum's variants each explored.
pub(crate) fn symbolic(item: &Item) -> String {
    let body = match &item.shape {
        Shape::Struct(body) => fresh_body("Self", body, "{}"),
        Shape::Enum(variants) if variants.is_empty() => {
            format!("{ASSUME}(false); ::core::unreachable!()")
        }
        Shape::Enum(variants) => {
            let arms: Vec<String> = variants
                .iter()
                .enumerate()
                .map(|(n, v)| {
                    let built = fresh_body(
                        &format!("Self::{}", v.name),
                        &v.body,
                        &format!("{{}}.{}", unraw(&v.name)),
                    );
                    format!("{n} => {{ {built} }}")
                })
                .collect();
            format!(
                "match {CHOOSE}({}) {{ {} _ => ::core::unreachable!() }}",
                variants.len(),
                arms.join(" ")
            )
        }
    };
    format!(
        "{} {{ fn fresh(name: &str) -> Self {{ {body} }} {} }}",
        item.header(SYMBOLIC, SYMBOLIC),
        allowed(&item.shape)
    )
}

/// `Symbolic::allowed`: every field of the struct, or of the variant it is,
/// in its range, at its default, or allowed by its own type.
fn allowed(shape: &Shape) -> String {
    let all = |body: &Body, locals: &[String]| {
        let fields = match body {
            Body::Named(fields) | Body::Tuple(fields) => fields.as_slice(),
            Body::Unit => &[],
        };
        let checks: Vec<String> = fields
            .iter()
            .zip(locals)
            .map(|(field, local)| {
                let ty = &field.ty;
                if field.default {
                    return format!("*{local} == <{ty} as ::core::default::Default>::default()");
                }
                let own = format!("<{ty} as {SYMBOLIC}>::allowed({local})");
                match &field.range {
                    Some(range) => format!("({range}).contains({local}) && {own}"),
                    None => own,
                }
            })
            .collect();
        if checks.is_empty() { "true".to_string() } else { checks.join(" && ") }
    };
    let body = match shape {
        Shape::Struct(body) => {
            let (pattern, locals) = binding("Self", body);
            format!("let {pattern} = self; {}", all(body, &locals))
        }
        Shape::Enum(variants) if variants.is_empty() => "match *self {}".to_string(),
        Shape::Enum(variants) => {
            let arms: Vec<String> = variants
                .iter()
                .map(|v| {
                    let (pattern, locals) = binding(&format!("Self::{}", v.name), &v.body);
                    format!("{pattern} => {},", all(&v.body, &locals))
                })
                .collect();
            format!("match self {{ {} }}", arms.join(" "))
        }
    };
    format!("fn allowed(&self) -> bool {{ {body} }}")
}

/// The expression that builds `path` with fresh fields; each symbol is named
/// `pattern` (with `{}` for the value's name) then `.field`.
fn fresh_body(path: &str, body: &Body, pattern: &str) -> String {
    let fresh = |index: usize, field: &Field, label: &str| {
        let local = format!("__field{index}");
        let ty = &field.ty;
        let value = if field.default {
            "::core::default::Default::default()".to_string()
        } else {
            format!("<{ty} as {SYMBOLIC}>::fresh(&::std::format!(\"{pattern}.{label}\", name))")
        };
        let mut code = format!("let {local}: {ty} = {value};");
        if let Some(range) = &field.range {
            let _ = write!(code, " {ASSUME}(({range}).contains(&{local}));");
        }
        (local, code)
    };
    match body {
        Body::Unit => path.to_string(),
        Body::Named(fields) => {
            let mut code = String::new();
            let mut parts = Vec::new();
            for (index, field) in fields.iter().enumerate() {
                let name = field.name.as_deref().unwrap_or_default();
                let (local, line) = fresh(index, field, &unraw(name));
                code.push_str(&line);
                parts.push(format!("{name}: {local}"));
            }
            format!("{code} {path} {{ {} }}", parts.join(", "))
        }
        Body::Tuple(fields) => {
            let mut code = String::new();
            let mut parts = Vec::new();
            for (index, field) in fields.iter().enumerate() {
                let (local, line) = fresh(index, field, &index.to_string());
                code.push_str(&line);
                parts.push(local);
            }
            format!("{code} {path}({})", parts.join(", "))
        }
    }
}

/// A pattern for `path` that binds each field of `body` to a local of its
/// own (`__field0`, ..), and those locals in order.
fn binding(path: &str, body: &Body) -> (String, Vec<String>) {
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

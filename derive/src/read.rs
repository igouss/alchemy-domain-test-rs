//! Reading the item a derive is on from its tokens: a struct (named, tuple
//! or unit) or an enum, with generics, a `where` clause and each field's
//! `#[symbolic(..)]`.

use proc_macro::{Delimiter, Spacing, TokenStream, TokenTree};

/// The impl's parameters, the type's arguments, and its type parameters.
type Generics = (Vec<String>, Vec<String>, Vec<String>);

/// What a field's `#[symbolic(..)]` says.
#[derive(Default)]
pub(crate) struct Field {
    /// The name, for a named field.
    pub(crate) name: Option<String>,
    pub(crate) ty: String,
    pub(crate) range: Option<String>,
    pub(crate) default: bool,
}

pub(crate) enum Body {
    Named(Vec<Field>),
    Tuple(Vec<Field>),
    Unit,
}

pub(crate) struct Variant {
    pub(crate) name: String,
    pub(crate) body: Body,
}

/// A struct's or an enum's shape, as a derive reads it.
pub(crate) struct Item {
    pub(crate) name: String,
    /// The impl's parameters, without defaults.
    impl_params: Vec<String>,
    /// The type's arguments.
    args: Vec<String>,
    /// Each type parameter, to bound in the derived impl.
    type_params: Vec<String>,
    /// What its own `where` clause says, without `where`.
    where_clause: String,
    pub(crate) shape: Shape,
}

pub(crate) enum Shape {
    Struct(Body),
    Enum(Vec<Variant>),
}

impl Item {
    /// `impl<..> {trait_path} for Name<..> where ..`, every type parameter
    /// bound by `bound`.
    pub(crate) fn header(&self, trait_path: &str, bound: &str) -> String {
        let mut wheres: Vec<String> = Vec::new();
        let existing = self.where_clause.trim().trim_end_matches(',');
        if !existing.is_empty() {
            wheres.push(existing.to_string());
        }
        wheres.extend(
            self.type_params
                .iter()
                .map(|param| format!("{param}: {bound}")),
        );
        let where_text = if wheres.is_empty() {
            String::new()
        } else {
            format!("where {}", wheres.join(", "))
        };
        let angle = |parts: &[String]| {
            if parts.is_empty() {
                String::new()
            } else {
                format!("<{}>", parts.join(", "))
            }
        };
        format!(
            "#[automatically_derived] impl{} {trait_path} for {}{} {where_text}",
            angle(&self.impl_params),
            self.name,
            angle(&self.args)
        )
    }
}

pub(crate) fn read_item(input: TokenStream, derived: &str) -> Result<Item, String> {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let mut i = 0;
    skip_attributes(&tokens, &mut i);
    skip_visibility(&tokens, &mut i);
    let kind = ident(&tokens, i).ok_or(format!("{derived} is derived for a struct or an enum"))?;
    i += 1;
    let name = ident(&tokens, i).ok_or("expected the type's name")?;
    i += 1;
    let generics = if is_punct(tokens.get(i), '<') {
        let start = i + 1;
        let end = closing_angle(&tokens, i)?;
        i = end + 1;
        split_top(&tokens[start..end])
    } else {
        Vec::new()
    };
    let (impl_params, args, type_params) = generics_of(&generics)?;
    let (shape, where_clause) = match kind.as_str() {
        "struct" => {
            let (body, clause) = struct_body(&tokens[i..])?;
            (Shape::Struct(body), clause)
        }
        "enum" => {
            let mut clause = String::new();
            if ident(&tokens, i).as_deref() == Some("where") {
                clause = where_of(&tokens[i..]);
                i += where_len(&tokens[i..]);
            }
            let Some(TokenTree::Group(g)) = tokens.get(i) else {
                return Err("expected the enum's variants".into());
            };
            (Shape::Enum(variants(g.stream())?), clause)
        }
        other => {
            return Err(format!(
                "{derived} is derived for a struct or an enum, not a {other}"
            ));
        }
    };
    let where_clause = where_clause.trim().trim_start_matches("where").to_string();
    Ok(Item {
        name,
        impl_params,
        args,
        type_params,
        where_clause,
        shape,
    })
}

/// A struct's fields, and its `where` clause: from the tokens after its generics.
fn struct_body(tokens: &[TokenTree]) -> Result<(Body, String), String> {
    let mut i = 0;
    let mut where_clause = String::new();
    loop {
        match tokens.get(i) {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                return Ok((Body::Named(fields(g.stream(), true)?), where_clause));
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                let body = Body::Tuple(fields(g.stream(), false)?);
                return Ok((body, where_of(&tokens[i + 1..])));
            }
            Some(TokenTree::Punct(p)) if p.as_char() == ';' => {
                return Ok((Body::Unit, where_clause));
            }
            Some(TokenTree::Ident(w)) if w.to_string() == "where" => {
                where_clause = where_of(&tokens[i..]);
                i += where_len(&tokens[i..]);
            }
            _ => return Err("expected the struct's fields".into()),
        }
    }
}

pub(crate) fn unraw(name: &str) -> String {
    name.strip_prefix("r#").unwrap_or(name).to_string()
}

fn ident(tokens: &[TokenTree], i: usize) -> Option<String> {
    match tokens.get(i) {
        Some(TokenTree::Ident(ident)) => Some(ident.to_string()),
        _ => None,
    }
}

fn is_punct(token: Option<&TokenTree>, c: char) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == c)
}

/// Skip `#[..]` attributes (doc comments are these too).
fn skip_attributes(tokens: &[TokenTree], i: &mut usize) {
    while is_punct(tokens.get(*i), '#') {
        *i += 1;
        if is_punct(tokens.get(*i), '!') {
            *i += 1;
        }
        *i += 1;
    }
}

/// Skip `pub`, `pub(crate)`, `pub(in path)`.
fn skip_visibility(tokens: &[TokenTree], i: &mut usize) {
    if ident(tokens, *i).as_deref() == Some("pub") {
        *i += 1;
        if let Some(TokenTree::Group(g)) = tokens.get(*i)
            && g.delimiter() == Delimiter::Parenthesis
        {
            *i += 1;
        }
    }
}

/// The index of the `>` that closes the `<` at `open`.
fn closing_angle(tokens: &[TokenTree], open: usize) -> Result<usize, String> {
    let mut depth = 0usize;
    let mut arrow = false;
    for (i, token) in tokens.iter().enumerate().skip(open) {
        if let TokenTree::Punct(p) = token {
            match p.as_char() {
                '<' => depth += 1,
                '>' if !arrow => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(i);
                    }
                }
                _ => {}
            }
            arrow = p.as_char() == '-' && p.spacing() == Spacing::Joint;
        } else {
            arrow = false;
        }
    }
    Err("unbalanced generics".into())
}

/// Split tokens at the commas outside any `<..>`.
fn split_top(tokens: &[TokenTree]) -> Vec<Vec<TokenTree>> {
    let mut parts = Vec::new();
    let mut part = Vec::new();
    let mut depth = 0i32;
    let mut arrow = false;
    for token in tokens {
        if let TokenTree::Punct(p) = token {
            match p.as_char() {
                '<' => depth += 1,
                '>' if !arrow => depth -= 1,
                ',' if depth == 0 => {
                    parts.push(std::mem::take(&mut part));
                    arrow = false;
                    continue;
                }
                _ => {}
            }
            arrow = p.as_char() == '-' && p.spacing() == Spacing::Joint;
        } else {
            arrow = false;
        }
        part.push(token.clone());
    }
    parts.push(part);
    parts.retain(|part| !part.is_empty());
    parts
}

fn text(tokens: &[TokenTree]) -> String {
    tokens.iter().cloned().collect::<TokenStream>().to_string()
}

/// The impl's parameters (without defaults), the type's arguments, and its
/// type parameters.
fn generics_of(params: &[Vec<TokenTree>]) -> Result<Generics, String> {
    let mut impl_params = Vec::new();
    let mut args = Vec::new();
    let mut type_params = Vec::new();
    for param in params {
        let until_default = param
            .iter()
            .position(|t| is_punct(Some(t), '='))
            .unwrap_or(param.len());
        let head = &param[..until_default];
        impl_params.push(text(head));
        match head.first() {
            Some(TokenTree::Punct(p)) if p.as_char() == '\'' => {
                args.push(text(&head[..2.min(head.len())]));
            }
            Some(TokenTree::Ident(i)) if i.to_string() == "const" => {
                args.push(ident(head, 1).ok_or("expected a const parameter's name")?);
            }
            Some(TokenTree::Ident(i)) => {
                args.push(i.to_string());
                type_params.push(i.to_string());
            }
            _ => return Err("a generic parameter Symbolic cannot read".into()),
        }
    }
    Ok((impl_params, args, type_params))
}

/// A `where` clause, up to the body or the `;`.
fn where_of(tokens: &[TokenTree]) -> String {
    text(&tokens[..where_len(tokens)])
}

fn where_len(tokens: &[TokenTree]) -> usize {
    if ident(tokens, 0).as_deref() != Some("where") {
        return 0;
    }
    tokens
        .iter()
        .position(|t| {
            is_punct(Some(t), ';')
                || matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
        })
        .unwrap_or(tokens.len())
}

/// The fields of a struct or a variant.
fn fields(stream: TokenStream, named: bool) -> Result<Vec<Field>, String> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out = Vec::new();
    for part in split_top(&tokens) {
        let mut field = Field::default();
        let mut i = 0;
        while is_punct(part.get(i), '#') {
            if let Some(TokenTree::Group(g)) = part.get(i + 1) {
                attribute(g.stream(), &mut field)?;
            }
            i += 2;
        }
        skip_visibility(&part, &mut i);
        if named {
            field.name = Some(ident(&part, i).ok_or("expected a field's name")?);
            i += 1;
            if !is_punct(part.get(i), ':') {
                return Err("expected `:` after a field's name".into());
            }
            i += 1;
        }
        field.ty = text(&part[i..]);
        out.push(field);
    }
    Ok(out)
}

/// Read `symbolic(range = ..)` or `symbolic(default)`; other attributes are not ours.
fn attribute(stream: TokenStream, field: &mut Field) -> Result<(), String> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    if ident(&tokens, 0).as_deref() != Some("symbolic") {
        return Ok(());
    }
    let Some(TokenTree::Group(args)) = tokens.get(1) else {
        return Err("expected #[symbolic(range = ..)] or #[symbolic(default)]".into());
    };
    let args: Vec<TokenTree> = args.stream().into_iter().collect();
    match ident(&args, 0).as_deref() {
        Some("default") if args.len() == 1 => field.default = true,
        Some("range") if is_punct(args.get(1), '=') && args.len() > 2 => {
            field.range = Some(text(&args[2..]));
        }
        _ => return Err("expected #[symbolic(range = ..)] or #[symbolic(default)]".into()),
    }
    Ok(())
}

fn variants(stream: TokenStream) -> Result<Vec<Variant>, String> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out = Vec::new();
    for part in split_top(&tokens) {
        let mut i = 0;
        skip_attributes(&part, &mut i);
        let name = ident(&part, i).ok_or("expected a variant's name")?;
        let body = match part.get(i + 1) {
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                Body::Named(fields(g.stream(), true)?)
            }
            Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis => {
                Body::Tuple(fields(g.stream(), false)?)
            }
            _ => Body::Unit,
        };
        out.push(Variant { name, body });
    }
    Ok(out)
}

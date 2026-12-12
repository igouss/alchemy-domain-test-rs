//! `#[derive(Symbolic)]`: a fresh value of a struct is each field fresh, of
//! an enum each variant explored with fresh fields; a value is allowed when
//! each field is what `fresh` assumes of it.

use crate::item::{absent, binding, bound, derive, header, matched};
use proc_macro2::{Literal, Span, TokenStream};
use quote::quote;
use syn::ext::IdentExt as _;
use syn::{
    Attribute, Error, Expr, Field, Fields, Generics, Ident, ItemEnum, ItemStruct, LitStr, Result,
    Token,
};

/// `Symbolic`: a struct's fields fresh, an enum's variants each explored;
/// or the errors that say why not.
pub(crate) fn symbolic(input: TokenStream) -> TokenStream {
    derive(input, "Symbolic", of_struct, of_enum)
}

fn of_struct(item: &ItemStruct) -> Result<TokenStream> {
    on_fields_only(&item.attrs)?;
    let body = Body::of(&quote!(Self), &item.fields)?;
    let allowed = bound(&body.pattern, &item.fields, &body.allowed());
    Ok(implemented(&item.ident, &item.generics, &body.fresh("{}"), &allowed))
}

fn of_enum(item: &ItemEnum) -> Result<TokenStream> {
    on_fields_only(item.attrs.iter().chain(item.variants.iter().flat_map(|v| &v.attrs)))?;
    let mut built = Vec::new();
    let mut checks = Vec::new();
    for variant in &item.variants {
        let ident = &variant.ident;
        let body = Body::of(&quote!(Self::#ident), &variant.fields)?;
        built.push(body.fresh(&format!("{{}}.{}", ident.unraw())));
        let (pattern, allowed) = (&body.pattern, body.allowed());
        checks.push(quote!(#pattern => #allowed,));
    }
    let fresh = if built.is_empty() {
        let assume = assume();
        quote!(#assume(false); ::core::unreachable!())
    } else {
        let among = Literal::usize_unsuffixed(built.len());
        let at = (0..built.len()).map(Literal::usize_unsuffixed);
        quote! {
            match ::alchemy_domain_test::symbolic::choose(#among) {
                #(#at => { #built })*
                _ => ::core::unreachable!()
            }
        }
    };
    Ok(implemented(&item.ident, &item.generics, &fresh, &matched(&checks)))
}

fn implemented(
    name: &Ident,
    generics: &Generics,
    fresh: &TokenStream,
    allowed: &TokenStream,
) -> TokenStream {
    let symbolic = symbolic_trait();
    let header = header(name, generics, &symbolic, &symbolic);
    quote! {
        #header {
            fn fresh(name: &str) -> Self { #fresh }
            fn allowed(&self) -> bool { #allowed }
        }
    }
}

fn symbolic_trait() -> TokenStream {
    quote!(::alchemy_domain_test::symbolic::Symbolic)
}

fn assume() -> TokenStream {
    quote!(::alchemy_domain_test::symbolic::assume)
}

/// No `#[symbolic(..)]` among `attrs`: it keeps a field, not a type or a variant.
fn on_fields_only<'a>(attrs: impl IntoIterator<Item = &'a Attribute>) -> Result<()> {
    absent(attrs, "symbolic", "#[symbolic(..)] goes on a field")
}

/// A struct's or a variant's fields: the pattern that binds each to its
/// local (and builds the value from them), and each field with its local
/// and what its `#[symbolic(..)]` keeps it to.
struct Body<'a> {
    pattern: TokenStream,
    fields: Vec<(&'a Field, Ident, Kept)>,
}

/// What a field's `#[symbolic(..)]` keeps it to.
enum Kept {
    Any,
    InRange(Expr),
    AtDefault,
}

impl<'a> Body<'a> {
    fn of(path: &TokenStream, fields: &'a Fields) -> Result<Body<'a>> {
        let (pattern, locals) = binding(path, fields);
        let fields = fields
            .iter()
            .zip(locals)
            .map(|(field, local)| Ok((field, local, kept(&field.attrs)?)))
            .collect::<Result<_>>()?;
        Ok(Body { pattern, fields })
    }

    /// Each field fresh, in order, and assumed in its range as it is made;
    /// then the value. Each symbol is named `prefix` (with `{}` for the
    /// value's name), then `.` and the field's name or index.
    fn fresh(&self, prefix: &str) -> TokenStream {
        let symbolic = symbolic_trait();
        let assume = assume();
        let made = self.fields.iter().enumerate().map(|(at, (field, local, kept))| {
            let ty = &field.ty;
            let label =
                field.ident.as_ref().map_or_else(|| at.to_string(), |i| i.unraw().to_string());
            let named = LitStr::new(&format!("{prefix}.{label}"), Span::call_site());
            let value = match kept {
                Kept::AtDefault => quote!(::core::default::Default::default()),
                Kept::Any | Kept::InRange(_) => {
                    quote!(<#ty as #symbolic>::fresh(&::std::format!(#named, name)))
                }
            };
            let assumed = match kept {
                Kept::InRange(range) => quote!(#assume((#range).contains(&#local));),
                Kept::Any | Kept::AtDefault => TokenStream::new(),
            };
            quote!(let #local: #ty = #value; #assumed)
        });
        let pattern = &self.pattern;
        quote!(#(#made)* #pattern)
    }

    /// Whether each field, bound to its local, is what `fresh` makes: in
    /// its range, at its default, and allowed by its own type.
    fn allowed(&self) -> TokenStream {
        let symbolic = symbolic_trait();
        let mut checks = self.fields.iter().map(|(field, local, kept)| {
            let ty = &field.ty;
            let own = quote!(<#ty as #symbolic>::allowed(#local));
            match kept {
                Kept::Any => own,
                Kept::InRange(range) => quote!((#range).contains(#local) && #own),
                Kept::AtDefault => quote!(*#local == <#ty as ::core::default::Default>::default()),
            }
        });
        match checks.next() {
            None => quote!(true),
            Some(first) => quote!(#first #(&& #checks)*),
        }
    }
}

fn kept(attrs: &[Attribute]) -> Result<Kept> {
    let mut kept = Kept::Any;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("symbolic")) {
        attr.parse_nested_meta(|meta| {
            let given = if meta.path.is_ident("range") {
                match meta.value()?.parse::<Expr>()? {
                    range @ Expr::Range(_) => Kept::InRange(range),
                    other => return Err(Error::new_spanned(other, "expected a range: `0..=255`")),
                }
            } else if meta.path.is_ident("default") {
                if !meta.input.is_empty() && !meta.input.peek(Token![,]) {
                    return Err(meta.error("`default` takes no value"));
                }
                Kept::AtDefault
            } else {
                return Err(meta.error("expected `range = ..` or `default`"));
            };
            if !matches!(kept, Kept::Any) {
                return Err(meta.error("a field is kept in one range or at its default"));
            }
            kept = given;
            Ok(())
        })?;
    }
    Ok(kept)
}

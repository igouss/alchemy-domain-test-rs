//! `#[derive(Message)]`: a message's tag, its visit of every field for
//! the sealed values it holds, and the code a printed story writes it as.

use crate::item::{absent, binding, bound, derive, header, matched};
use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt as _;
use syn::{Attribute, Error, Fields, Ident, ItemEnum, ItemStruct, LitStr, Path, Result};

pub(crate) fn message(input: TokenStream) -> TokenStream {
    derive(input, "Message", of_struct, of_enum)
}

fn of_struct(item: &ItemStruct) -> Result<TokenStream> {
    untagged(item.fields.iter().flat_map(|field| &field.attrs))?;
    let Said { tag, transparent } = said(&item.attrs)?;
    let tag = tag.unwrap_or_else(|| named(&item.ident));
    let (pattern, locals) = binding(&quote!(Self), &item.fields);
    let (seal, unsealed) = handed_on(&locals);
    let seal = bound(&pattern, &item.fields, &seal);
    let unsealed = bound(&pattern, &item.fields, &unsealed);
    let message = message_trait();
    let code = match (transparent, locals.as_slice()) {
        (None, _) => code(&item.ident.to_string(), &item.fields, &locals),
        (Some(_), [field]) => quote!(#message::fmt_code(#field, f)),
        (Some(transparent), _) => return Err(Error::new_spanned(transparent, TRANSPARENT)),
    };
    let code = bound(&pattern, &item.fields, &code);
    let message = header(&item.ident, &item.generics, &message, &message);
    let methods = methods(&seal, &unsealed, &code, !locals.is_empty());
    Ok(quote!(#message { fn tag(&self) -> &::core::primitive::str { #tag } #methods }))
}

fn of_enum(item: &ItemEnum) -> Result<TokenStream> {
    let fields = item.variants.iter().flat_map(|v| v.fields.iter().flat_map(|f| &f.attrs));
    untagged(item.attrs.iter().chain(fields))?;
    let tags = item
        .variants
        .iter()
        .map(|v| match said(&v.attrs)? {
            Said { transparent: Some(transparent), .. } => {
                Err(Error::new_spanned(transparent, TRANSPARENT))
            }
            said => Ok(said.tag.unwrap_or_else(|| named(&v.ident))),
        })
        .collect::<Result<Vec<LitStr>>>()?;
    distinct(&tags)?;
    let names = item.variants.iter().map(|v| v.ident.unraw().to_string());
    let mut tagged = Vec::new();
    let mut seals = Vec::new();
    let mut unsealeds = Vec::new();
    let mut codes = Vec::new();
    for (variant, tag) in item.variants.iter().zip(&tags) {
        let ident = &variant.ident;
        let kind = match variant.fields {
            Fields::Named(_) => quote!(Self::#ident { .. }),
            Fields::Unnamed(_) => quote!(Self::#ident(..)),
            Fields::Unit => quote!(Self::#ident),
        };
        tagged.push(quote!(#kind => #tag,));
        let (pattern, locals) = binding(&quote!(Self::#ident), &variant.fields);
        let (seal, unsealed) = handed_on(&locals);
        let code = code(&format!("{}::{ident}", item.ident), &variant.fields, &locals);
        seals.push(quote!(#pattern => { #seal }));
        unsealeds.push(quote!(#pattern => { #unsealed }));
        codes.push(quote!(#pattern => { #code }));
    }
    let (tag, seal, unsealed) = (matched(&tagged), matched(&seals), matched(&unsealeds));
    let code = matched(&codes);
    let message = message_trait();
    let message = header(&item.ident, &item.generics, &message, &message);
    let any = item.variants.iter().any(|variant| !variant.fields.is_empty());
    let methods = methods(&seal, &unsealed, &code, any);
    Ok(quote! {
        #message {
            const VARIANTS: &'static [(&'static ::core::primitive::str, &'static ::core::primitive::str)] = &[#((#names, #tags)),*];
            fn tag(&self) -> &::core::primitive::str { #tag }
            #methods
        }
    })
}

fn message_trait() -> TokenStream {
    quote!(::alchemy_domain_test::Message)
}

const TRANSPARENT: &str =
    "a transparent message is a struct with exactly one field, written as that field";

#[derive(Default)]
pub(crate) struct Said {
    pub(crate) tag: Option<LitStr>,
    pub(crate) transparent: Option<Path>,
}

pub(crate) fn named(ident: &Ident) -> LitStr {
    LitStr::new(&ident.unraw().to_string(), ident.span())
}

pub(crate) fn said(attrs: &[Attribute]) -> Result<Said> {
    let mut said = Said::default();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("message")) {
        let mut given = false;
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("transparent") {
                if said.transparent.is_some() {
                    return Err(meta.error("a message says `transparent` once"));
                }
                said.transparent = Some(meta.path);
            } else if meta.path.is_ident("tag") {
                if said.tag.is_some() {
                    return Err(meta.error("a message has one tag"));
                }
                let lit = meta.value()?.parse::<LitStr>()?;
                if lit.value().is_empty() {
                    return Err(Error::new(lit.span(), "a message's tag is not empty"));
                }
                said.tag = Some(lit);
            } else {
                return Err(meta.error("expected `tag = \"..\"` or `transparent`"));
            }
            given = true;
            Ok(())
        })?;
        if !given {
            let expected = "expected #[message(tag = \"..\")] or #[message(transparent)]";
            return Err(Error::new_spanned(attr, expected));
        }
    }
    Ok(said)
}

/// An enum is tagged by its variants, and a field by its own type.
fn untagged<'a>(attrs: impl IntoIterator<Item = &'a Attribute>) -> Result<()> {
    let placed = "#[message(..)] goes on a struct or an enum's variant: `tag = \"..\"` on either, `transparent` on a struct with one field";
    absent(attrs, "message", placed)
}

/// No two variants share a tag: what tells an event apart.
fn distinct(tags: &[LitStr]) -> Result<()> {
    for (at, tag) in tags.iter().enumerate() {
        if let Some(earlier) = tags[..at].iter().find(|earlier| earlier.value() == tag.value()) {
            let text = format!("two variants are tagged {:?}", tag.value());
            let mut error = Error::new(earlier.span(), &text);
            error.combine(Error::new(tag.span(), text));
            return Err(error);
        }
    }
    Ok(())
}

fn methods(
    seal: &TokenStream,
    unsealed: &TokenStream,
    code: &TokenStream,
    any: bool,
) -> TokenStream {
    let seal_param = if any { quote!(seal) } else { quote!(_) };
    quote! {
        fn seal(&mut self, #seal_param: &mut ::alchemy_domain_test::vault::Seal) { #seal }
        fn unsealed(&self) -> ::core::option::Option<&::core::primitive::str> { #unsealed }
        fn fmt_code(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result { #code }
    }
}

fn code(path: &str, fields: &Fields, locals: &[Ident]) -> TokenStream {
    let message = message_trait();
    let fields_code =
        locals.iter().map(|local| quote!(&::core::fmt::from_fn(|f| #message::fmt_code(#local, f))));
    match fields {
        Fields::Named(named) if named.named.is_empty() => {
            let text = format!("{path} {{}}");
            quote!(f.write_str(#text))
        }
        Fields::Unnamed(unnamed) if unnamed.unnamed.is_empty() => {
            let text = format!("{path}()");
            quote!(f.write_str(#text))
        }
        Fields::Named(_) => {
            let names =
                fields.iter().filter_map(|field| field.ident.as_ref()).map(Ident::to_string);
            quote!(f.debug_struct(#path)#(.field(#names, #fields_code))*.finish())
        }
        Fields::Unnamed(_) => quote!(f.debug_tuple(#path)#(.field(#fields_code))*.finish()),
        Fields::Unit => quote!(f.write_str(#path)),
    }
}

fn handed_on(locals: &[Ident]) -> (TokenStream, TokenStream) {
    let message = message_trait();
    let seal = quote!(#(#message::seal(#locals, seal);)*);
    let unsealed = match locals.split_first() {
        None => quote!(::core::option::Option::None),
        Some((first, rest)) => {
            quote!(#message::unsealed(#first) #(.or_else(move || #message::unsealed(#rest)))*)
        }
    };
    (seal, unsealed)
}

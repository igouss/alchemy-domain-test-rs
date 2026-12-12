//! `#[derive(Message)]`: a message's tag, and its visit of every field for
//! the sealed values it holds.

use crate::item::{absent, binding, bound, derive, header, matched};
use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt as _;
use syn::{Attribute, Error, Fields, Ident, ItemEnum, ItemStruct, LitStr, Result};

/// `Message` and, for an enum, `VariantTags`; or the errors that say why not.
pub(crate) fn message(input: TokenStream) -> TokenStream {
    derive(input, "Message", of_struct, of_enum)
}

fn of_struct(item: &ItemStruct) -> Result<TokenStream> {
    untagged(item.fields.iter().flat_map(|field| &field.attrs))?;
    let tag = tag_of(&item.attrs)?.unwrap_or_else(|| named(&item.ident));
    let (pattern, locals) = binding(&quote!(Self), &item.fields);
    let (seal, unsealed) = handed_on(&locals);
    let seal = bound(&pattern, &item.fields, &seal);
    let unsealed = bound(&pattern, &item.fields, &unsealed);
    let message = message_trait();
    let message = header(&item.ident, &item.generics, &message, &message);
    let methods = methods(&seal, &unsealed, !locals.is_empty());
    Ok(quote!(#message { fn tag(&self) -> &str { #tag } #methods }))
}

fn of_enum(item: &ItemEnum) -> Result<TokenStream> {
    let fields = item.variants.iter().flat_map(|v| v.fields.iter().flat_map(|f| &f.attrs));
    untagged(item.attrs.iter().chain(fields))?;
    let tags = item
        .variants
        .iter()
        .map(|v| Ok(tag_of(&v.attrs)?.unwrap_or_else(|| named(&v.ident))))
        .collect::<Result<Vec<LitStr>>>()?;
    distinct(&tags)?;
    let names = item.variants.iter().map(|v| v.ident.unraw().to_string());
    let mut tagged = Vec::new();
    let mut seals = Vec::new();
    let mut unsealeds = Vec::new();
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
        seals.push(quote!(#pattern => { #seal }));
        unsealeds.push(quote!(#pattern => { #unsealed }));
    }
    let (tag, seal, unsealed) = (matched(&tagged), matched(&seals), matched(&unsealeds));
    let message = message_trait();
    let variant_tags = quote!(::alchemy_domain_test::message::VariantTags);
    let variant_tags = header(&item.ident, &item.generics, &variant_tags, &message);
    let message = header(&item.ident, &item.generics, &message, &message);
    let any = item.variants.iter().any(|variant| !variant.fields.is_empty());
    let methods = methods(&seal, &unsealed, any);
    Ok(quote! {
        #message { fn tag(&self) -> &str { #tag } #methods }
        #variant_tags {
            const VARIANTS: &'static [(&'static str, &'static str)] = &[#((#names, #tags)),*];
        }
    })
}

fn message_trait() -> TokenStream {
    quote!(::alchemy_domain_test::message::Message)
}

/// A struct's tag, or a variant's, unless it says another: its name, without its `r#`.
pub(crate) fn named(ident: &Ident) -> LitStr {
    LitStr::new(&ident.unraw().to_string(), ident.span())
}

/// The tag `#[message(tag = "..")]` gives, if it is among `attrs`.
pub(crate) fn tag_of(attrs: &[Attribute]) -> Result<Option<LitStr>> {
    let mut tag = None;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("message")) {
        let mut given = false;
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("tag") {
                return Err(meta.error("expected `tag = \"..\"`"));
            }
            if tag.is_some() {
                return Err(meta.error("a message has one tag"));
            }
            let lit = meta.value()?.parse::<LitStr>()?;
            if lit.value().is_empty() {
                return Err(Error::new(lit.span(), "a message's tag is not empty"));
            }
            tag = Some(lit);
            given = true;
            Ok(())
        })?;
        if !given {
            return Err(Error::new_spanned(attr, "expected #[message(tag = \"..\")]"));
        }
    }
    Ok(tag)
}

/// No `#[message(..)]` among `attrs`: an enum is tagged by its variants, and
/// a field by its own type.
fn untagged<'a>(attrs: impl IntoIterator<Item = &'a Attribute>) -> Result<()> {
    absent(attrs, "message", "#[message(tag = \"..\")] tags a struct or an enum's variant")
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

/// `Message::seal` and `Message::unsealed` around their bodies, the seal
/// named only when a field takes it.
fn methods(seal: &TokenStream, unsealed: &TokenStream, any: bool) -> TokenStream {
    let seal_param = if any { quote!(seal) } else { quote!(_) };
    quote! {
        fn seal(&mut self, #seal_param: &mut ::alchemy_domain_test::vault::Seal) { #seal }
        fn unsealed(&self) -> ::core::option::Option<&str> { #unsealed }
    }
}

/// Each local handed on in order: to `Message::seal`, and to
/// `Message::unsealed` until one answers.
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

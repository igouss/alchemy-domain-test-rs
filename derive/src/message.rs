//! `#[derive(Message)]`: a message's tag, and its visit of every field for
//! the sealed values it holds.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::ext::IdentExt as _;
use syn::{Attribute, Error, Fields, Generics, Ident, Item, ItemEnum, ItemStruct, LitStr, Result};

/// `Message` and, for an enum, `VariantTags`; or the errors that say why not.
pub(crate) fn message(input: TokenStream) -> TokenStream {
    let derived = match syn::parse2::<Item>(input) {
        Ok(Item::Struct(item)) => of_struct(&item),
        Ok(Item::Enum(item)) => of_enum(&item),
        Ok(other) => Err(Error::new_spanned(other, "Message is derived for a struct or an enum")),
        Err(error) => Err(error),
    };
    derived.unwrap_or_else(Error::into_compile_error)
}

fn of_struct(item: &ItemStruct) -> Result<TokenStream> {
    untagged(item.fields.iter().flat_map(|field| &field.attrs))?;
    let tag = tag_of(&item.attrs)?.unwrap_or_else(|| named(&item.ident));
    let (pattern, locals) = binding(&quote!(Self), &item.fields);
    let (seal, unsealed) = handed_on(&locals);
    let (seal, unsealed) = if locals.is_empty() {
        (seal, unsealed)
    } else {
        (quote!(let #pattern = self; #seal), quote!(let #pattern = self; #unsealed))
    };
    let message = header(&item.ident, &item.generics, &message_trait());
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
    let mut kinds = Vec::new();
    let mut seals = Vec::new();
    let mut unsealeds = Vec::new();
    let mut any = false;
    for variant in &item.variants {
        let ident = &variant.ident;
        kinds.push(match variant.fields {
            Fields::Named(_) => quote!(Self::#ident { .. }),
            Fields::Unnamed(_) => quote!(Self::#ident(..)),
            Fields::Unit => quote!(Self::#ident),
        });
        let (pattern, locals) = binding(&quote!(Self::#ident), &variant.fields);
        any |= !locals.is_empty();
        let (seal, unsealed) = handed_on(&locals);
        seals.push(quote!(#pattern => { #seal }));
        unsealeds.push(quote!(#pattern => { #unsealed }));
    }
    let (tag, seal, unsealed) = if item.variants.is_empty() {
        (quote!(match *self {}), quote!(match *self {}), quote!(match *self {}))
    } else {
        (
            quote!(match self { #(#kinds => #tags,)* }),
            quote!(match self { #(#seals)* }),
            quote!(match self { #(#unsealeds)* }),
        )
    };
    let message = header(&item.ident, &item.generics, &message_trait());
    let methods = methods(&seal, &unsealed, any);
    let variant_tags = quote!(::alchemy_domain_test::message::VariantTags);
    let variant_tags = header(&item.ident, &item.generics, &variant_tags);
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
fn named(ident: &Ident) -> LitStr {
    LitStr::new(&ident.unraw().to_string(), ident.span())
}

/// The tag `#[message(tag = "..")]` gives, if it is among `attrs`.
fn tag_of(attrs: &[Attribute]) -> Result<Option<LitStr>> {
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
            tag = Some(meta.value()?.parse::<LitStr>()?);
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
    match attrs.into_iter().find(|attr| attr.path().is_ident("message")) {
        Some(attr) => Err(Error::new_spanned(
            attr,
            "#[message(tag = \"..\")] tags a struct or an enum's variant",
        )),
        None => Ok(()),
    }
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

/// `impl<..> {trait_path} for Name<..> where ..`, every type parameter a `Message`.
fn header(name: &Ident, generics: &Generics, trait_path: &TokenStream) -> TokenStream {
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    let existing = where_clause.into_iter().flat_map(|clause| &clause.predicates);
    let params = generics.type_params().map(|param| &param.ident);
    let message = message_trait();
    quote! {
        #[automatically_derived]
        impl #impl_generics #trait_path for #name #type_generics
        where #(#existing,)* #(#params: #message,)*
    }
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

/// A pattern for `path` that binds each of `fields` to a local of its own
/// (`__field0`, ..), and those locals in order.
fn binding(path: &TokenStream, fields: &Fields) -> (TokenStream, Vec<Ident>) {
    let locals: Vec<Ident> = (0..fields.len()).map(|at| format_ident!("__field{at}")).collect();
    let pattern = match fields {
        Fields::Named(_) => {
            let names = fields.iter().map(|field| &field.ident);
            quote!(#path { #(#names: #locals),* })
        }
        Fields::Unnamed(_) => quote!(#path(#(#locals),*)),
        Fields::Unit => path.clone(),
    };
    (pattern, locals)
}

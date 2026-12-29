//! What the derives share: the struct or enum they are on, the impl they
//! write for it, and a pattern that binds its fields.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Attribute, Error, Fields, Generics, Ident, Item, ItemEnum, ItemStruct, Result};

pub(crate) fn derive(
    input: TokenStream,
    name: &str,
    of_struct: impl FnOnce(&ItemStruct) -> Result<TokenStream>,
    of_enum: impl FnOnce(&ItemEnum) -> Result<TokenStream>,
) -> TokenStream {
    let refused = format!("{name} is derived for a struct or an enum");
    let derived = match syn::parse2::<Item>(input) {
        Ok(Item::Struct(item)) => of_struct(&item),
        Ok(Item::Enum(item)) => of_enum(&item),
        Ok(Item::Union(item)) => Err(Error::new(item.union_token.span, refused)),
        Ok(other) => Err(Error::new_spanned(other, refused)),
        Err(error) => Err(error),
    };
    derived.unwrap_or_else(Error::into_compile_error)
}

pub(crate) fn header(
    name: &Ident,
    generics: &Generics,
    trait_path: &TokenStream,
    bound: &TokenStream,
) -> TokenStream {
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    let existing = where_clause.into_iter().flat_map(|clause| &clause.predicates);
    let lifetimes = generics.lifetimes().map(|lt| &lt.lifetime);
    let params = generics.type_params().map(|param| &param.ident);
    quote! {
        #[automatically_derived]
        impl #impl_generics #trait_path for #name #type_generics
        where #(#existing,)* #(#lifetimes: 'static,)* #(#params: #bound,)*
    }
}

/// The pattern is also the expression that builds `path` from the locals.
pub(crate) fn binding(path: &TokenStream, fields: &Fields) -> (TokenStream, Vec<Ident>) {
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

pub(crate) fn bound(pattern: &TokenStream, fields: &Fields, body: &TokenStream) -> TokenStream {
    if fields.is_empty() { body.clone() } else { quote!(let #pattern = self; #body) }
}

pub(crate) fn matched(arms: &[TokenStream]) -> TokenStream {
    if arms.is_empty() { quote!(match *self {}) } else { quote!(match self { #(#arms)* }) }
}

pub(crate) fn absent<'a>(
    attrs: impl IntoIterator<Item = &'a Attribute>,
    attribute: &str,
    placed: &str,
) -> Result<()> {
    match attrs.into_iter().find(|attr| attr.path().is_ident(attribute)) {
        Some(attr) => Err(Error::new_spanned(attr, placed)),
        None => Ok(()),
    }
}

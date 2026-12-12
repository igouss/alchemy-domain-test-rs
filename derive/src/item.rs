//! What both derives share: the struct or enum they are on, the impl they
//! write for it, and a pattern that binds its fields.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Attribute, Error, Fields, Generics, Ident, Item, ItemEnum, ItemStruct, Result};

/// The derive of `name` on a struct or an enum, or the errors that say why not.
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

/// `impl<..> {trait_path} for Name<..> where ..`, every type parameter bound by `bound`.
pub(crate) fn header(
    name: &Ident,
    generics: &Generics,
    trait_path: &TokenStream,
    bound: &TokenStream,
) -> TokenStream {
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();
    let existing = where_clause.into_iter().flat_map(|clause| &clause.predicates);
    let params = generics.type_params().map(|param| &param.ident);
    quote! {
        #[automatically_derived]
        impl #impl_generics #trait_path for #name #type_generics
        where #(#existing,)* #(#params: #bound,)*
    }
}

/// A pattern for `path` that binds each of `fields` to a local of its own
/// (`__field0`, ..), and those locals in order. The pattern is also the
/// expression that builds `path` from them.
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

/// `body`, with `self`'s `fields` bound by `pattern` (from [`binding`]) when it has any.
pub(crate) fn bound(pattern: &TokenStream, fields: &Fields, body: &TokenStream) -> TokenStream {
    if fields.is_empty() { body.clone() } else { quote!(let #pattern = self; #body) }
}

/// `match self` over one arm per variant; `match *self {}` for an enum with none.
pub(crate) fn matched(arms: &[TokenStream]) -> TokenStream {
    if arms.is_empty() { quote!(match *self {}) } else { quote!(match self { #(#arms)* }) }
}

/// No `#[{attribute}(..)]` among `attrs`: the derive reads it only where
/// `placed` says.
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

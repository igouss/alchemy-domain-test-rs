//! The derives of a block's declaration. `#[derive(Block)]` names a block
//! after its type; the derive of a block that only declares (`Command`,
//! `Query`, `View`, `Projection`, `Stream`, `Policy`, `Saga`, `Signal`)
//! names it too, and declares it as its attribute says, each type the
//! attribute leaves out at its default.

mod processes;
mod reads;
mod requests;

pub(crate) use processes::{policy, saga, signal};
pub(crate) use reads::{projection, stream, view};
pub(crate) use requests::{command, query};

use crate::item::{derive, header};
use crate::message::named;
use proc_macro2::{Span, TokenStream};
use quote::{ToTokens, quote, quote_spanned};
use syn::parse::Parse;
use syn::{Attribute, Error, Generics, Ident, LitStr, Result, Token, Type, parenthesized};

/// `Block`: named by its type, unless `#[block(name = "..")]` says.
pub(crate) fn block(input: TokenStream) -> TokenStream {
    declaration(input, "Block", "block", &["name"], |_| Ok(TokenStream::new()))
}

/// The derive `derive` on a struct or an enum: the `Block` it is, named as
/// `#[{attribute}(..)]` says (of the `keys` it takes), and what `declare`
/// writes from what the attribute says.
fn declaration(
    input: TokenStream,
    derive_name: &str,
    attribute: &str,
    keys: &[&str],
    declare: impl Fn(&Declaring<'_>) -> Result<TokenStream>,
) -> TokenStream {
    let write = |ident: &Ident, generics: &Generics, attrs: &[Attribute]| {
        let declaring = Declaring { ident, generics, declared: declared(attrs, attribute, keys)? };
        let name = declaring.declared.name(ident);
        let block = named_block(ident, generics, &name, &quote!('static));
        let declaration = declare(&declaring)?;
        Ok(quote!(#block #declaration))
    };
    derive(
        input,
        derive_name,
        |item| write(&item.ident, &item.generics, &item.attrs),
        |item| write(&item.ident, &item.generics, &item.attrs),
    )
}

/// `impl Block` for the type, named `name`, every type parameter bound by `bound`.
fn named_block(
    ident: &Ident,
    generics: &Generics,
    name: &impl ToTokens,
    bound: &TokenStream,
) -> TokenStream {
    let header = header(ident, generics, &quote!(::alchemy_domain_test::Block), bound);
    quote!(#header { const NAME: &'static str = #name; })
}

/// The type a declaration's derive is on, and what its attribute says.
struct Declaring<'a> {
    ident: &'a Ident,
    generics: &'a Generics,
    declared: Declared,
}

impl Declaring<'_> {
    /// `impl<..> {trait_path} for Name<..>`, every type parameter `'static`.
    fn header(&self, trait_path: &TokenStream) -> TokenStream {
        header(self.ident, self.generics, trait_path, &quote!('static))
    }
}

/// What a declaration's attribute says: each key at most once.
#[derive(Default)]
struct Declared {
    name: Option<LitStr>,
    types: Vec<(String, Type)>,
    /// The lists of types: `sources(A, B)`, `rewrites(A)`, `writes(Card)`.
    lists: Vec<Listed>,
    /// What a query waits for: `projection`, `view` or `stream`, and which.
    waits: Vec<(Ident, Type)>,
}

impl Declared {
    fn ty(&self, key: &str) -> Option<&Type> {
        self.types.iter().find(|(given, _)| given == key).map(|(_, ty)| ty)
    }

    /// The list given to `key`, as the tuple its block declares, spanned
    /// where the attribute writes it, which a refusal of the list points at:
    /// `(A, B,)`, or `()` when it gives none.
    fn tuple(&self, key: &str) -> TokenStream {
        let Some(Listed { span, types, .. }) = self.lists.iter().find(|list| list.key == key)
        else {
            return quote!(());
        };
        quote_spanned!(*span=> (#(#types,)*))
    }

    fn or_unit(&self, key: &str) -> TokenStream {
        self.ty(key).map_or_else(|| quote!(()), ToTokens::to_token_stream)
    }

    fn or_infallible(&self, key: &str) -> TokenStream {
        let infallible = quote!(::core::convert::Infallible);
        self.ty(key).map_or(infallible, ToTokens::to_token_stream)
    }

    /// The name it gives, or the type's.
    fn name(&self, ident: &Ident) -> TokenStream {
        self.name.as_ref().map_or_else(|| named(ident).to_token_stream(), ToTokens::to_token_stream)
    }
}

/// A list of types an attribute gives `key`, and where it writes it: `(A, B)`.
struct Listed {
    key: String,
    span: Span,
    types: Vec<Type>,
}

/// The type given to `key`, refused where it writes out the default: a
/// `context = ()` or a `rejection = Infallible`, so a guard spelled as the
/// default is not read as a different one.
fn typed(key: &str, ty: Type) -> Result<Type> {
    match key {
        "context" if matches!(&ty, Type::Tuple(unit) if unit.elems.is_empty()) => {
            Err(Error::new_spanned(ty, "`context = ()` is the default: omit it"))
        }
        "rejection" if is_infallible(&ty) => {
            Err(Error::new_spanned(ty, "`rejection = Infallible` is the default: omit it"))
        }
        _ => Ok(ty),
    }
}

/// `Infallible` or `!`, by any path: the rejection nothing is.
fn is_infallible(ty: &Type) -> bool {
    match ty {
        Type::Never(_) => true,
        Type::Path(path) if path.qself.is_none() => (path.path.segments.last())
            .is_some_and(|last| last.arguments.is_none() && last.ident == "Infallible"),
        _ => false,
    }
}

/// The keys whose value is a list of types, `sources(A, B)`.
const LISTS: [&str; 3] = ["sources", "rewrites", "writes"];

/// The most types a list holds: the longest tuple its block's trait takes.
const LONGEST: usize = 12;

/// What every `#[{attribute}(..)]` among `attrs` says, of the `keys` it
/// takes: `name = ".."`, a list (`sources(A, B)`), `waits(view = V)`, or a type.
fn declared(attrs: &[Attribute], attribute: &str, keys: &[&str]) -> Result<Declared> {
    let mut declared = Declared::default();
    let mut given: Vec<String> = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident(attribute)) {
        attr.parse_nested_meta(|meta| {
            let key = (meta.path.get_ident().map(ToString::to_string))
                .filter(|key| keys.contains(&key.as_str()))
                .ok_or_else(|| meta.error(format!("expected one of: {}", keys.join(", "))))?;
            if given.contains(&key) {
                return Err(meta.error(format!("{key} is declared once")));
            }
            match key.as_str() {
                "name" => {
                    let name = meta.value()?.parse::<LitStr>()?;
                    if name.value().is_empty() {
                        return Err(Error::new(name.span(), "a name is not empty"));
                    }
                    declared.name = Some(name);
                }
                "waits" => meta.parse_nested_meta(|wait| {
                    let kind = (wait.path.get_ident())
                        .filter(|kind| ["projection", "view", "stream"].iter().any(|k| kind == k))
                        .ok_or_else(|| wait.error("expected projection, view or stream"))?
                        .clone();
                    declared.waits.push((kind, wait.value()?.parse()?));
                    Ok(())
                })?,
                list if LISTS.contains(&list) => {
                    let listed;
                    let span = parenthesized!(listed in meta.input).span.join();
                    let types = listed.parse_terminated(Type::parse, Token![,])?;
                    if types.len() > LONGEST {
                        let text = format!("{key} lists at most {LONGEST} types");
                        return Err(Error::new_spanned(&types, text));
                    }
                    let types = types.into_iter().collect();
                    declared.lists.push(Listed { key: key.clone(), span, types });
                }
                _ => declared.types.push((key.clone(), typed(&key, meta.value()?.parse()?)?)),
            }
            given.push(key);
            Ok(())
        })?;
    }
    Ok(declared)
}

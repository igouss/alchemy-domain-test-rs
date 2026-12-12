//! `#[derive(Command)]`, `#[derive(Query)]`, `#[derive(View)]` and
//! `#[derive(Stream)]`: a block's declaration, as its attribute says it,
//! each type the attribute leaves out at its default.

use crate::item::{derive, header};
use crate::message::{named, tag_of};
use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::parse::Parse;
use syn::{Attribute, Error, Generics, Ident, LitStr, Result, Token, Type, parenthesized};

/// `Command`: named by its tag, its context, rejection and reply `()`,
/// `Never` and `()` unless `#[command(..)]` says.
pub(crate) fn command(input: TokenStream) -> TokenStream {
    derive(
        input,
        "Command",
        |item| {
            let declared = declared(&item.attrs, "command", &["context", "rejection", "reply"])?;
            let name = tag_of(&item.attrs)?.unwrap_or_else(|| named(&item.ident));
            let (context, rejection) =
                (declared.or_unit("context"), declared.or_never("rejection"));
            let reply = declared.or_unit("reply");
            let command = quote!(::alchemy_domain_test::aggregate::Command);
            let message = quote!(::alchemy_domain_test::message::Message);
            let header = header(&item.ident, &item.generics, &command, &message);
            Ok(quote! {
                #header {
                    const NAME: &'static str = #name;
                    type Rejection = #rejection;
                    type Reply = #reply;
                    type Context = #context;
                }
            })
        },
        |item| Err(Error::new(item.enum_token.span, "a command is a struct: its name is its tag")),
    )
}

/// `Query`: its input, output, rejection and context `()`, `()`, `Never`
/// and `()` unless `#[query(..)]` says (upstream's `input` and
/// `success` are optional too), and what it waits for.
pub(crate) fn query(input: TokenStream) -> TokenStream {
    let keys = ["name", "input", "output", "rejection", "context", "waits"];
    declaration(input, "Query", |ident, generics, attrs| {
        let declared = declared(attrs, "query", &keys)?;
        let name = declared.name(ident);
        let (input, output) = (declared.or_unit("input"), declared.or_unit("output"));
        let (rejection, context) = (declared.or_never("rejection"), declared.or_unit("context"));
        let waits = (!declared.waits.is_empty()).then(|| {
            let kinds = declared.waits.iter().map(|(kind, _)| kind);
            let types = declared.waits.iter().map(|(_, ty)| ty);
            quote! {
                fn waits_for(waits: &mut ::alchemy_domain_test::query::Waits) {
                    waits #(.#kinds::<#types>())*;
                }
            }
        });
        let header =
            header(ident, generics, &quote!(::alchemy_domain_test::query::Query), &quote!('static));
        Ok(quote! {
            #header {
                const NAME: &'static str = #name;
                type Input = #input;
                type Output = #output;
                type Rejection = #rejection;
                type Context = #context;
                #waits
            }
        })
    })
}

/// `View`: its sources as `#[view(..)]` says, and its state, events,
/// context and rejection `()`, `Never`, `()` and `Never` unless it says.
pub(crate) fn view(input: TokenStream) -> TokenStream {
    let keys = ["name", "state", "event", "context", "rejection", "sources"];
    declaration(input, "View", |ident, generics, attrs| {
        let declared = declared(attrs, "view", &keys)?;
        let name = declared.name(ident);
        let (state, event) = (declared.or_unit("state"), declared.or_never("event"));
        let (context, rejection) = (declared.or_unit("context"), declared.or_never("rejection"));
        let sources = &declared.sources;
        let param = if sources.is_empty() { quote!(_) } else { quote!(sources) };
        let header =
            header(ident, generics, &quote!(::alchemy_domain_test::view::View), &quote!('static));
        Ok(quote! {
            #header {
                const NAME: &'static str = #name;
                type State = #state;
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
                fn sources(#param: &mut ::alchemy_domain_test::view::ViewSources<Self>) {
                    #(sources.from::<#sources>();)*
                }
            }
        })
    })
}

/// `Stream`: its events as `#[stream(..)]` says, and its context and
/// rejection `()` and `Never` unless it says.
pub(crate) fn stream(input: TokenStream) -> TokenStream {
    let keys = ["name", "event", "context", "rejection"];
    declaration(input, "Stream", |ident, generics, attrs| {
        let declared = declared(attrs, "stream", &keys)?;
        let name = declared.name(ident);
        let event = declared.ty("event").ok_or_else(|| {
            Error::new(ident.span(), format!("{ident} declares its event: #[stream(event = ..)]"))
        })?;
        let (context, rejection) = (declared.or_unit("context"), declared.or_never("rejection"));
        let stream = quote!(::alchemy_domain_test::projection::Stream);
        let header = header(ident, generics, &stream, &quote!('static));
        Ok(quote! {
            #header {
                const NAME: &'static str = #name;
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
            }
        })
    })
}

/// The derive of `name` on a struct or an enum, which `declare` writes
/// from the type's name, generics and attributes.
fn declaration(
    input: TokenStream,
    name: &str,
    declare: impl Fn(&Ident, &Generics, &[Attribute]) -> Result<TokenStream>,
) -> TokenStream {
    derive(
        input,
        name,
        |item| declare(&item.ident, &item.generics, &item.attrs),
        |item| declare(&item.ident, &item.generics, &item.attrs),
    )
}

/// What a declaration's attribute says: each key at most once.
#[derive(Default)]
struct Declared {
    name: Option<LitStr>,
    types: Vec<(String, Type)>,
    sources: Vec<Type>,
    /// What a query waits for: `projection`, `view` or `stream`, and which.
    waits: Vec<(Ident, Type)>,
}

impl Declared {
    fn ty(&self, key: &str) -> Option<&Type> {
        self.types.iter().find(|(given, _)| given == key).map(|(_, ty)| ty)
    }

    fn or_unit(&self, key: &str) -> TokenStream {
        self.ty(key).map_or_else(|| quote!(()), ToTokens::to_token_stream)
    }

    fn or_never(&self, key: &str) -> TokenStream {
        let never = quote!(::alchemy_domain_test::message::Never);
        self.ty(key).map_or(never, ToTokens::to_token_stream)
    }

    /// The name it gives, or the type's.
    fn name(&self, ident: &Ident) -> TokenStream {
        self.name.as_ref().map_or_else(|| named(ident).to_token_stream(), ToTokens::to_token_stream)
    }
}

/// What every `#[{attribute}(..)]` among `attrs` says, of the `keys` it
/// takes: `name = ".."`, `sources(A, B)`, `waits(view = V)`, or a type.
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
                "sources" => {
                    let listed;
                    parenthesized!(listed in meta.input);
                    declared.sources =
                        listed.parse_terminated(Type::parse, Token![,])?.into_iter().collect();
                }
                "waits" => meta.parse_nested_meta(|wait| {
                    let kind = (wait.path.get_ident())
                        .filter(|kind| ["projection", "view", "stream"].iter().any(|k| kind == k))
                        .ok_or_else(|| wait.error("expected projection, view or stream"))?
                        .clone();
                    declared.waits.push((kind, wait.value()?.parse()?));
                    Ok(())
                })?,
                _ => declared.types.push((key.clone(), meta.value()?.parse()?)),
            }
            given.push(key);
            Ok(())
        })?;
    }
    Ok(declared)
}

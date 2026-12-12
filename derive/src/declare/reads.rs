//! `#[derive(View)]`, `#[derive(Projection)]` and `#[derive(Stream)]`:
//! what a model builds from its events for clients to read.

use super::{Declaring, declaration};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{Error, Type};

/// `View`: its sources as `#[view(..)]` says, and its state, events,
/// context and rejection `()`, `Never`, `()` and `Never` unless it says;
/// `UnguardedView` when it says neither of the last two.
pub(crate) fn view(input: TokenStream) -> TokenStream {
    let keys = ["name", "state", "event", "context", "rejection", "sources"];
    declaration(input, "View", "view", &keys, |view| {
        let declared = &view.declared;
        let (state, event) = (declared.or_unit("state"), declared.or_never("event"));
        let (context, rejection) = (declared.or_unit("context"), declared.or_never("rejection"));
        let sources = (declared.list("sources").iter()).map(|source| quote!(from::<#source>));
        let sources = sources_fn(&quote!(::alchemy_domain_test::view::ViewSources), sources);
        let header = view.header(&quote!(::alchemy_domain_test::view::View));
        let unguarded = unguarded(view, &quote!(::alchemy_domain_test::read::UnguardedView))?;
        Ok(quote! {
            #header {
                type State = #state;
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
                #sources
            }
            #unguarded
        })
    })
}

/// `Projection`: the sources it consumes, the ones whose rewrites it
/// follows and the streams it writes, as `#[projection(..)]` says.
pub(crate) fn projection(input: TokenStream) -> TokenStream {
    let keys = ["name", "sources", "rewrites", "writes"];
    declaration(input, "Projection", "projection", &keys, |projection| {
        let declared = &projection.declared;
        let sources = (declared.list("sources").iter().map(|source| quote!(from::<#source>)))
            .chain(declared.list("rewrites").iter().map(|source| quote!(rewrites::<#source>)))
            .chain(declared.list("writes").iter().map(|stream| quote!(writes::<#stream>)));
        let list = quote!(::alchemy_domain_test::projection::ProjectionSources);
        let sources = sources_fn(&list, sources);
        let header = projection.header(&quote!(::alchemy_domain_test::projection::Projection));
        Ok(quote!(#header { #sources }))
    })
}

/// `Stream`: its events as `#[stream(..)]` says, and its context and
/// rejection `()` and `Never` unless it says; `UnguardedStream` when it
/// says neither.
pub(crate) fn stream(input: TokenStream) -> TokenStream {
    declaration(input, "Stream", "stream", &["name", "event", "context", "rejection"], |stream| {
        let declared = &stream.declared;
        let ident = stream.ident;
        let event = declared.ty("event").ok_or_else(|| {
            Error::new(ident.span(), format!("{ident} declares its event: #[stream(event = ..)]"))
        })?;
        let (context, rejection) = (declared.or_unit("context"), declared.or_never("rejection"));
        let header = stream.header(&quote!(::alchemy_domain_test::stream::Stream));
        let unguarded = unguarded(stream, &quote!(::alchemy_domain_test::read::UnguardedStream))?;
        Ok(quote! {
            #header {
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
            }
            #unguarded
        })
    })
}

/// `impl {marker}` for a view or a stream whose attribute says neither a
/// context nor a rejection: anyone reads it. One that writes out the
/// default, `context = ()` or `rejection = Never`, is refused, so a
/// guard spelled as the default is not read as a different one.
fn unguarded(block: &Declaring<'_>, marker: &TokenStream) -> Result<TokenStream, Error> {
    let declared = &block.declared;
    let (context, rejection) = (declared.ty("context"), declared.ty("rejection"));
    if let Some(unit) =
        context.filter(|ty| matches!(ty, Type::Tuple(unit) if unit.elems.is_empty()))
    {
        return Err(Error::new_spanned(unit, "`context = ()` is the default: omit it"));
    }
    if let Some(never) = rejection.filter(|ty| is_never(ty)) {
        return Err(Error::new_spanned(never, "`rejection = Never` is the default: omit it"));
    }
    if context.is_some() || rejection.is_some() {
        return Ok(TokenStream::new());
    }
    let header = block.header(marker);
    Ok(quote!(#header {}))
}

/// `Never`, `Infallible` or `!`, by any path: the rejection nothing is.
fn is_never(ty: &Type) -> bool {
    match ty {
        Type::Never(_) => true,
        Type::Path(path) if path.qself.is_none() => {
            (path.path.segments.last()).is_some_and(|last| {
                last.arguments.is_none() && (last.ident == "Never" || last.ident == "Infallible")
            })
        }
        _ => false,
    }
}

/// `fn sources(sources: &mut {list}<Self>)`, which makes each of `calls`
/// on `sources` in turn: `sources.from::<Account>();`.
pub(super) fn sources_fn(
    list: &TokenStream,
    calls: impl Iterator<Item = TokenStream>,
) -> TokenStream {
    let calls: Vec<TokenStream> = calls.collect();
    let param = if calls.is_empty() { quote!(_) } else { quote!(sources) };
    quote! {
        fn sources(#param: &mut #list<Self>) {
            #(sources.#calls();)*
        }
    }
}

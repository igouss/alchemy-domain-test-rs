//! `#[derive(View)]`, `#[derive(Projection)]` and `#[derive(Stream)]`:
//! what a model builds from its events for clients to read.

use super::declaration;
use proc_macro2::TokenStream;
use quote::quote;
use syn::Error;

/// `View`: its sources as `#[view(..)]` says, and its state, events,
/// context and rejection `()`, `Infallible`, `()` and `Infallible` unless it says.
pub(crate) fn view(input: TokenStream) -> TokenStream {
    let keys = ["name", "state", "event", "context", "rejection", "sources"];
    declaration(input, "View", "view", &keys, |view| {
        let declared = &view.declared;
        let (state, event) = (declared.or_unit("state"), declared.or_infallible("event"));
        let (context, rejection) =
            (declared.or_unit("context"), declared.or_infallible("rejection"));
        let sources = declared.tuple("sources");
        let header = view.header(&quote!(::alchemy_domain_test::view::View));
        Ok(quote! {
            #header {
                type State = #state;
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
                type Sources = #sources;
            }
        })
    })
}

/// `Projection`: the sources it consumes, the ones whose rewrites it
/// follows and the streams it writes, as `#[projection(..)]` says.
pub(crate) fn projection(input: TokenStream) -> TokenStream {
    let keys = ["name", "sources", "rewrites", "writes"];
    declaration(input, "Projection", "projection", &keys, |projection| {
        let declared = &projection.declared;
        let sources = declared.tuple("sources");
        let rewrites = declared.tuple("rewrites");
        let writes = declared.tuple("writes");
        let header = projection.header(&quote!(::alchemy_domain_test::projection::Projection));
        Ok(quote! {
            #header {
                type Sources = #sources;
                type Rewrites = #rewrites;
                type Writes = #writes;
            }
        })
    })
}

/// `Stream`: its events as `#[stream(..)]` says, and its context and
/// rejection `()` and `Infallible` unless it says.
pub(crate) fn stream(input: TokenStream) -> TokenStream {
    declaration(input, "Stream", "stream", &["name", "event", "context", "rejection"], |stream| {
        let declared = &stream.declared;
        let ident = stream.ident;
        let event = declared.ty("event").ok_or_else(|| {
            Error::new(ident.span(), format!("{ident} declares its event: #[stream(event = ..)]"))
        })?;
        let (context, rejection) =
            (declared.or_unit("context"), declared.or_infallible("rejection"));
        let header = stream.header(&quote!(::alchemy_domain_test::stream::Stream));
        Ok(quote! {
            #header {
                type Event = #event;
                type Context = #context;
                type Rejection = #rejection;
            }
        })
    })
}

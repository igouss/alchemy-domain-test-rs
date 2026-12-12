//! `#[derive(Command)]` and `#[derive(Query)]`: what a client sends.

use super::{declaration, named_block};
use crate::item::{derive, header};
use crate::message::{named, tag_of};
use proc_macro2::TokenStream;
use quote::quote;
use syn::Error;

/// `Command`: named by its tag, its context, rejection and reply `()`,
/// `Never` and `()` unless `#[command(..)]` says.
pub(crate) fn command(input: TokenStream) -> TokenStream {
    derive(
        input,
        "Command",
        |item| {
            let declared =
                super::declared(&item.attrs, "command", &["context", "rejection", "reply"])?;
            let name = tag_of(&item.attrs)?.unwrap_or_else(|| named(&item.ident));
            let (context, rejection) =
                (declared.or_unit("context"), declared.or_never("rejection"));
            let reply = declared.or_unit("reply");
            let message = quote!(::alchemy_domain_test::message::Message);
            let block = named_block(&item.ident, &item.generics, &name, &message);
            let command = quote!(::alchemy_domain_test::aggregate::Command);
            let header = header(&item.ident, &item.generics, &command, &message);
            Ok(quote! {
                #block
                #header {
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
/// `success` are optional too), and what it waits for. A query that says
/// its `rows` (upstream's `paged: true`) answers a `Page` of them; any
/// other is an `UnpagedQuery`.
pub(crate) fn query(input: TokenStream) -> TokenStream {
    let keys = ["name", "input", "output", "rows", "rejection", "context", "waits"];
    declaration(input, "Query", "query", &keys, |query| {
        let declared = &query.declared;
        let api = quote!(::alchemy_domain_test::query);
        let (output, paging, unpaged) = match (declared.ty("rows"), declared.ty("output")) {
            (Some(_), Some(output)) => {
                let message = "a paged query declares its `rows`, and answers a `Page` of them";
                return Err(Error::new_spanned(output, message));
            }
            (Some(row), None) => {
                (quote!(#api::Page<#row>), quote!(#api::Paged<#row>), TokenStream::new())
            }
            (None, _) => {
                let header = query.header(&quote!(#api::UnpagedQuery));
                (declared.or_unit("output"), quote!(#api::Unpaged), quote!(#header {}))
            }
        };
        let input = declared.or_unit("input");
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
        let header = query.header(&quote!(#api::Query));
        Ok(quote! {
            #header {
                type Input = #input;
                type Output = #output;
                type Rejection = #rejection;
                type Context = #context;
                type Paging = #paging;
                #waits
            }
            #unpaged
        })
    })
}

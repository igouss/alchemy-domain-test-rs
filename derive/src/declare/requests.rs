//! `#[derive(Command)]` and `#[derive(Query)]`: what a client sends.

use super::{declaration, named_block};
use crate::item::{derive, header};
use crate::message::{Said, named, said};
use proc_macro2::TokenStream;
use quote::quote;
use syn::Error;

pub(crate) fn command(input: TokenStream) -> TokenStream {
    derive(
        input,
        "Command",
        |item| {
            let declared =
                super::declared(&item.attrs, "command", &["context", "rejection", "reply"])?;
            let Said { tag, transparent } = said(&item.attrs)?;
            if let Some(transparent) = transparent {
                let written = "a printed story writes a command as itself: `transparent` is for a value a message holds";
                return Err(Error::new_spanned(transparent, written));
            }
            let name = tag.unwrap_or_else(|| named(&item.ident));
            let (context, rejection) =
                (declared.or_unit("context"), declared.or_infallible("rejection"));
            let (reply, replying) = match declared.ty("reply") {
                Some(reply) => (quote!(#reply), quote!(::alchemy_domain_test::aggregate::Replied)),
                None => (quote!(()), quote!(::alchemy_domain_test::aggregate::NoReply)),
            };
            let message = quote!(::alchemy_domain_test::Message);
            let block = named_block(&item.ident, &item.generics, &name, &message);
            let command = quote!(::alchemy_domain_test::Command);
            let header = header(&item.ident, &item.generics, &command, &message);
            Ok(quote! {
                #block
                #header {
                    type Rejection = #rejection;
                    type Reply = #reply;
                    type Replying = #replying;
                    type Context = #context;
                }
            })
        },
        |item| Err(Error::new(item.enum_token.span, "a command is a struct: its name is its tag")),
    )
}

/// Upstream's `input` and `success` are optional too. A query that says its
/// `rows` (upstream's `paged: true`) answers a `Page` of them.
pub(crate) fn query(input: TokenStream) -> TokenStream {
    let keys = ["name", "input", "output", "rows", "rejection", "context", "waits"];
    declaration(input, "Query", "query", &keys, |query| {
        let declared = &query.declared;
        let (output, paging) = match (declared.ty("rows"), declared.ty("output")) {
            (Some(_), Some(output)) => {
                let message = "a paged query declares its `rows`, and answers a `Page` of them";
                return Err(Error::new_spanned(output, message));
            }
            (Some(row), None) => (
                quote!(::alchemy_domain_test::query::Page<#row>),
                quote!(::alchemy_domain_test::query::Paged<#row>),
            ),
            (None, _) => {
                (declared.or_unit("output"), quote!(::alchemy_domain_test::query::Unpaged))
            }
        };
        let input = declared.or_unit("input");
        let (rejection, context) =
            (declared.or_infallible("rejection"), declared.or_unit("context"));
        let waits = (!declared.waits.is_empty()).then(|| {
            let kinds = declared.waits.iter().map(|(kind, _)| kind);
            let types = declared.waits.iter().map(|(_, ty)| ty);
            quote! {
                fn waits_for(waits: &mut ::alchemy_domain_test::query::Waits) {
                    waits #(.#kinds::<#types>())*;
                }
            }
        });
        let header = query.header(&quote!(::alchemy_domain_test::query::Query));
        Ok(quote! {
            #header {
                type Input = #input;
                type Output = #output;
                type Rejection = #rejection;
                type Context = #context;
                type Paging = #paging;
                #waits
            }
        })
    })
}

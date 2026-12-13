//! `#[derive(Policy)]`, `#[derive(Saga)]` and `#[derive(Signal)]`: what
//! reacts to a model's events, and the processes it starts.

use super::declaration;
use proc_macro2::TokenStream;
use quote::quote;

/// `Policy`: the sources it reacts to, as `#[policy(..)]` says.
pub(crate) fn policy(input: TokenStream) -> TokenStream {
    declaration(input, "Policy", "policy", &["name", "sources"], |policy| {
        let sources = policy.declared.tuple("sources");
        let header = policy.header(&quote!(::alchemy_domain_test::policy::Policy));
        Ok(quote!(#header { type Sources = #sources; }))
    })
}

/// `Saga`: its input, output and rejection `()`, `()` and `Infallible` unless
/// `#[saga(..)]` says.
pub(crate) fn saga(input: TokenStream) -> TokenStream {
    declaration(input, "Saga", "saga", &["name", "input", "output", "rejection"], |saga| {
        let declared = &saga.declared;
        let (input, output) = (declared.or_unit("input"), declared.or_unit("output"));
        let rejection = declared.or_infallible("rejection");
        let header = saga.header(&quote!(::alchemy_domain_test::saga::Saga));
        Ok(quote! {
            #header {
                type Input = #input;
                type Output = #output;
                type Rejection = #rejection;
            }
        })
    })
}

/// `Signal`: the value it is completed with, `()` unless `#[signal(..)]` says.
pub(crate) fn signal(input: TokenStream) -> TokenStream {
    declaration(input, "Signal", "signal", &["name", "value"], |signal| {
        let value = signal.declared.or_unit("value");
        let header = signal.header(&quote!(::alchemy_domain_test::saga::Signal));
        Ok(quote!(#header { type Value = #value; }))
    })
}

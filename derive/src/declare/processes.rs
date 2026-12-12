//! `#[derive(Policy)]`, `#[derive(Saga)]` and `#[derive(Signal)]`: what
//! reacts to a model's events, and the processes it starts.

use super::declaration;
use super::reads::sources_fn;
use proc_macro2::TokenStream;
use quote::quote;

/// `Policy`: the sources it reacts to, as `#[policy(..)]` says.
pub(crate) fn policy(input: TokenStream) -> TokenStream {
    declaration(input, "Policy", "policy", &["name", "sources"], |policy| {
        let sources =
            (policy.declared.list("sources").iter()).map(|source| quote!(from::<#source>));
        let sources = sources_fn(&quote!(::alchemy_domain_test::policy::PolicySources), sources);
        let header = policy.header(&quote!(::alchemy_domain_test::policy::Policy));
        Ok(quote!(#header { #sources }))
    })
}

/// `Saga`: its input, output, rejection and context `()`, `()`, `Never`
/// and `()` unless `#[saga(..)]` says.
pub(crate) fn saga(input: TokenStream) -> TokenStream {
    let keys = ["name", "input", "output", "rejection", "context"];
    declaration(input, "Saga", "saga", &keys, |saga| {
        let declared = &saga.declared;
        let (input, output) = (declared.or_unit("input"), declared.or_unit("output"));
        let (rejection, context) = (declared.or_never("rejection"), declared.or_unit("context"));
        let header = saga.header(&quote!(::alchemy_domain_test::saga::Saga));
        Ok(quote! {
            #header {
                type Input = #input;
                type Output = #output;
                type Rejection = #rejection;
                type Context = #context;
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

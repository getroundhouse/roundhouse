//! A protocol trait describes the wire methods in one direction. It expands into the request enum,
//! typed calls and the dispatch arms a handler must cover.

#![warn(clippy::wildcard_enum_match_arm)]

mod declare;
mod expand;

use proc_macro::TokenStream;
use quote::quote;

/// The trait's name gives the request and response enums their prefix. `#[protocol(asks)]` is the
/// opposite direction on the worker link, where a worker asks and the hub answers.
#[proc_macro_attribute]
pub fn protocol(args: TokenStream, input: TokenStream) -> TokenStream {
    declare::protocol(args.into(), input.into()).map_or_else(syn::Error::into_compile_error, expand::protocol).into()
}

/// Encode each field by its explicit `#[n(...)]` number. A type used inside another message needs its
/// own annotation since the enclosing map has no say in how its values are encoded.
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new_spanned(proc_macro2::TokenStream::from(args), "message takes no arguments")
            .into_compile_error()
            .into();
    }
    let input = proc_macro2::TokenStream::from(input);
    quote! {
        #[derive(::minicbor::Encode, ::minicbor::Decode)]
        #[cbor(map)]
        #input
    }
    .into()
}

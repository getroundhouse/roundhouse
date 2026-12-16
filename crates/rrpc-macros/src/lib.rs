#![warn(clippy::wildcard_enum_match_arm)]

mod declare;
mod generate;
mod protocol;

use proc_macro::TokenStream;
use quote::quote;

#[proc_macro_attribute]
pub fn service(args: TokenStream, input: TokenStream) -> TokenStream {
    if !args.is_empty() {
        return syn::Error::new_spanned(proc_macro2::TokenStream::from(args), "service takes no arguments")
            .into_compile_error()
            .into();
    }
    generate::expand(input.into()).unwrap_or_else(syn::Error::into_compile_error).into()
}

#[proc_macro_attribute]
pub fn protocol(args: TokenStream, input: TokenStream) -> TokenStream {
    protocol::expand(args.into(), input.into()).unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Use a numbered CBOR map at every nesting level. Transparent IDs encode as their inner value.
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    let mode = if args.is_empty() {
        quote!(map)
    } else if args.to_string() == "transparent" {
        quote!(transparent)
    } else {
        return syn::Error::new_spanned(
            proc_macro2::TokenStream::from(args),
            "expected message or message(transparent)",
        )
        .into_compile_error()
        .into();
    };
    let input = proc_macro2::TokenStream::from(input);
    quote! {
        #[derive(::rrpc::minicbor::Encode, ::rrpc::minicbor::Decode)]
        #[cbor(#mode, crate = "::rrpc::minicbor")]
        #input
    }
    .into()
}

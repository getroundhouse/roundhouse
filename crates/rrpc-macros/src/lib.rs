#![warn(clippy::wildcard_enum_match_arm)]

mod declare;
mod generate;
mod open;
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
/// `message(open)` decodes new variant numbers as `Self::Unknown` or the value in `message(open = ...)`.
/// This keeps a new value in an optional field distinct from a missing field.
#[proc_macro_attribute]
pub fn message(args: TokenStream, input: TokenStream) -> TokenStream {
    let mode = if args.is_empty() {
        quote!(map)
    } else if args.to_string() == "transparent" {
        quote!(transparent)
    } else {
        let option = syn::parse_macro_input!(args as syn::Meta);
        let unknown = match option {
            syn::Meta::Path(path) if path.is_ident("open") => quote!(Self::Unknown),
            syn::Meta::NameValue(pair) if pair.path.is_ident("open") => {
                let value = pair.value;
                quote!(#value)
            }
            syn::Meta::Path(_) | syn::Meta::List(_) | syn::Meta::NameValue(_) => {
                return syn::Error::new_spanned(option, "expected message, message(open) or message(transparent)")
                    .into_compile_error()
                    .into();
            }
        };
        return open::expand(input.into(), &unknown).unwrap_or_else(syn::Error::into_compile_error).into();
    };
    let input = proc_macro2::TokenStream::from(input);
    quote! {
        #[derive(::rrpc::minicbor::Encode, ::rrpc::minicbor::Decode)]
        #[cbor(#mode, crate = "::rrpc::minicbor")]
        #input
    }
    .into()
}

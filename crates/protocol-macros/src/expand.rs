use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::Visibility;

use crate::declare::{Method, Protocol};

struct Names {
    wire: Ident,
    incoming: Ident,
    respond: Ident,
    tagged: Ident,
    request: Ident,
    convert: Ident,
    reply: Ident,
}

impl Names {
    fn for_protocol(name: &Ident, asks: bool) -> Self {
        if asks {
            Self {
                wire: format_ident!("{name}Ask"),
                incoming: format_ident!("IncomingAsk"),
                respond: format_ident!("AnswerWith"),
                tagged: format_ident!("AskReply"),
                request: format_ident!("Ask"),
                convert: format_ident!("into_ask"),
                reply: format_ident!("Answer"),
            }
        } else {
            Self {
                wire: format_ident!("{name}Request"),
                incoming: format_ident!("Incoming"),
                respond: format_ident!("Respond"),
                tagged: format_ident!("{name}Response"),
                request: format_ident!("Request"),
                convert: format_ident!("into_request"),
                reply: format_ident!("Reply"),
            }
        }
    }

    fn responder(&self, vis: &Visibility) -> TokenStream {
        let Self { respond, tagged, reply, .. } = self;
        quote! {
            #vis trait #respond: Sized {
                fn respond<R: #reply>(value: R) -> Self;
            }
            impl #respond for #tagged {
                fn respond<R: #reply>(value: R) -> Self {
                    value.tagged()
                }
            }
            impl #respond for crate::rpc::StreamReply {
                fn respond<R: #reply>(value: R) -> Self {
                    Self::response(value)
                }
            }
        }
    }

    fn caller(&self, method: &Method) -> TokenStream {
        let Self { request, convert, reply, wire, .. } = self;
        let Method { variant, input, reply: output, .. } = method;
        let request_body = if method.unit {
            // A request that has acquired fields must never silently discard them.
            quote! { let Self = self; #wire::#variant }
        } else {
            quote! { #wire::#variant(self) }
        };
        let subscription = method.item.as_ref().map(|item| {
            quote! {
                impl crate::rpc::Subscription for #input {
                    type Item = #item;
                }
            }
        });
        quote! {
            impl #request for #input {
                type #reply = #output;
                fn #convert(self) -> #wire {
                    #request_body
                }
            }
            #subscription
        }
    }
}

pub(crate) fn protocol(protocol: Protocol) -> TokenStream {
    let Protocol { name, visibility: vis, docs, asks, methods } = protocol;
    let names = Names::for_protocol(&name, asks);
    let Names { wire, incoming, respond, .. } = &names;
    let responder = names.responder(&vis);
    let callers = methods.iter().map(|method| names.caller(method));
    let mut variants = TokenStream::new();
    let mut handlers = TokenStream::new();
    let mut routes = TokenStream::new();
    let mut dispatch = TokenStream::new();
    for method in &methods {
        let Method { name, variant, docs, input, reply, unit, route, .. } = method;
        let tag = name.to_string();
        // Remove `unit` when the last JSON reader goes. These dates assume the next breaks replace JSON.
        // Goes at client protocol 8 for clients on 6.
        // Goes at worker protocol 8 for workers on 6.
        // Goes at provider protocol 3 for providers on 1.
        // A unit variant accepts fields a newer build added. A variant wrapping a unit struct
        // rejects them, even though callers use the same named Rust request either way.
        let payload = (!unit).then(|| quote!((#input)));
        let argument = (!unit).then(|| quote!(#input,));
        let ignored = (!unit).then(|| quote!((_)));
        let binding = (!unit).then(|| quote!((value)));
        let value = (!unit).then(|| quote!(value,));
        variants.extend(quote!(#(#docs)* #[serde(rename = #tag)] #variant #payload,));
        handlers.extend(quote!(#variant(#argument fn(#reply) -> T),));
        routes.extend(quote!(Self::#variant #ignored => crate::rpc::Route::#route,));
        dispatch.extend(quote!(Self::#variant #binding => #incoming::#variant(#value T::respond),));
    }
    quote! {
        #(#docs)*
        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
        #[serde(tag = "method")]
        #vis enum #wire {
            #variants
            #[serde(other)]
            Unknown,
        }
        #vis enum #incoming<T> {
            #handlers
            Unknown,
        }
        #responder
        impl #wire {
            pub fn route(&self) -> crate::rpc::Route {
                match self {
                    #routes
                    Self::Unknown => crate::rpc::Route::Call,
                }
            }
            pub fn dispatch<T: #respond>(self) -> #incoming<T> {
                match self {
                    #dispatch
                    Self::Unknown => #incoming::Unknown,
                }
            }
        }
        #(#callers)*
    }
}

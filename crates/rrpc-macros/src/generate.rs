use proc_macro2::{Ident, TokenStream};
use quote::{format_ident, quote};
use syn::{Error, ItemTrait, Result, Visibility};

use crate::declare::Method;

pub(crate) fn expand(input: TokenStream) -> Result<TokenStream> {
    let item: ItemTrait = syn::parse2(input)?;
    let (name, vis, docs) = (&item.ident, &item.vis, &item.attrs);
    if !item.supertraits.is_empty() || !item.generics.params.is_empty() || item.items.is_empty() {
        return Err(Error::new_spanned(name, "expected a service trait with methods"));
    }
    let client = format_ident!("{name}Client");
    let service = format_ident!("{name}Service");
    let methods = item.items.into_iter().map(|m| Method::parse(m, name)).collect::<Result<Vec<_>>>()?;
    let declarations = methods.iter().map(signature);
    let descriptors = methods.iter().map(|m| descriptor(name, m));
    let calls = methods.iter().map(|m| caller(name, vis, m));
    let registration = methods.iter().map(|m| register(name, m));
    let events = methods.iter().filter_map(|m| {
        let method = &m.name;

        m.events.as_ref().map(|(body, _)| quote! {#vis fn #method #body})
    });
    let subscriptions = methods.iter().any(|m| m.reader.is_some());
    Ok(quote! {
        #(#docs)* #vis trait #name: Send + Sync + 'static {
            #(#declarations)*
        }
        #[derive(Clone)]
        #vis struct #client(::rrpc::Client);
        impl #client {
            #vis fn new(client: ::rrpc::Client) -> Self { Self(client) }
            #(#calls)*
        }
        impl ::std::convert::From<::rrpc::Client> for #client {
            fn from(client: ::rrpc::Client) -> Self { Self(client) }
        }
        impl ::std::convert::AsRef<::rrpc::Client> for #client {
            fn as_ref(&self) -> &::rrpc::Client { &self.0 }
        }
        #vis struct #service;
        impl #service {
            #(#events)*
            #vis const SUBSCRIPTIONS: bool = #subscriptions;
            #vis fn methods() -> Vec<::rrpc::Method> { vec![#(#descriptors),*] }
            #vis fn register<H: #name>(router: &mut ::rrpc::Router, handler: ::std::sync::Arc<H>) {
                #(#registration)*
            }
        }
    })
}

fn signature(m: &Method) -> TokenStream {
    let Method { name, args, inputs, response, docs, .. } = m;
    let result =
        if m.reader.is_some() { quote!(::rrpc::Result<#response>) } else { quote!(::rrpc::HandlerResult<#response>) };
    quote! {
        #(#docs)*
        fn #name(&self, cx: ::rrpc::Context, #(#args: #inputs),*)
            -> impl ::std::future::Future<Output=#result> + Send;
    }
}

fn descriptor(service: &Ident, m: &Method) -> TokenStream {
    let Method { name, kind, inputs, output, timeout, .. } = m;
    let id = format!("{service}.{name}");
    let ordered = m.order.is_some();
    quote! { ::rrpc::Method {
        name: #id, kind: #kind, timeout: #timeout, ordered: #ordered,
        input: stringify!(#(#inputs),*), output: stringify!(#output)
    } }
}

fn register(service: &Ident, m: &Method) -> TokenStream {
    let Method { name, args, inputs, .. } = m;
    let id = format!("{service}.{name}");
    let order = m.order.as_ref().map(|expr| {
        quote! {
            router.ordered(#id, |bytes| {
                let (#(#args,)*) : (#(#inputs,)*) = ::rrpc::decode(bytes).map_err(|_| ::rrpc::Error::Unsupported)?;
                let _ = (#(&#args,)*);
                #expr
            });
        }
    });
    let incoming = m.reader.is_none().then(|| {
        let key = m.order.as_ref().map_or_else(|| quote!(None), |key| quote!(Some(#key?)));
        quote!(let __rrpc_inbound = (cx.method().kind, cx.deadline(), #key);)
    });
    let reply = match (m.reader.is_some(), m.refusal) {
        (false, _) => quote!(result.dispatch(__rrpc_inbound)),
        (true, false) => quote!(result.response()),
        (true, true) => quote!(match result {
            ::rrpc::Admission::Accepted(feed) => feed.response(),
            ::rrpc::Admission::Refused(reason) => Ok(::rrpc::Response::Refused(::rrpc::encode(reason)?)),
        }),
    };
    quote! {
        {
            let handler = handler.clone();
            #order
            router.register(#id, move |cx, bytes| {
                let handler = handler.clone();
                Box::pin(async move {
                    let (#(#args,)*) : (#(#inputs,)*) = ::rrpc::decode(&bytes).map_err(|_| ::rrpc::Error::Unsupported)?;

                    #incoming
                    let result = <H as #service>::#name(&*handler, cx, #(#args),*).await?;
                    #reply
                })
            });
        }
    }
}

fn caller(service: &Ident, vis: &Visibility, m: &Method) -> TokenStream {
    let Method { name, args, inputs, response, docs, call, .. } = m;
    let id = format!("{service}.{name}");
    let order = m.order.as_ref().map_or_else(|| quote!(None), |key| quote!(Some(#key?)));
    let request = quote!({
        let __rrpc_order = #order;
        self.0.request(#id, ::rrpc::encode((#(&#args,)*))?, __rrpc_order)
    });
    if let Some(read) = &m.reader {
        let policy = m.events.as_ref().map(|(_, policy)| quote!(,#policy));
        return quote! {
            #(#docs)* #vis fn #name(&self, #(#args: #inputs),*) -> #read {
                <#read>::new(self.0.clone(), (|| #request)() #policy)
            }
        };
    }
    quote! {
        #(#docs)* #vis fn #name(&self, #(#args: #inputs),*) -> #call<#response> {
            <#call<#response>>::new(self.0.clone(), (|| #request)())
        }
    }
}

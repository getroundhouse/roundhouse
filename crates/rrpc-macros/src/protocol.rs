use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::Parser as _;
use syn::{Error, Expr, ItemTrait, Result, TypeParamBound};

pub(crate) fn expand(args: TokenStream, input: TokenStream) -> Result<TokenStream> {
    let item: ItemTrait = syn::parse2(input)?;
    let (name, vis, docs) = (&item.ident, &item.vis, &item.attrs);
    if !item.items.is_empty() || item.supertraits.is_empty() || !item.generics.params.is_empty() {
        return Err(Error::new_spanned(name, "compose services with trait Direction: First + Second {}"));
    }
    let Options { wire, direction, caller, open, read } = options(args, name)?;
    let mut modules = Vec::new();
    let mut traits = Vec::new();
    for bound in item.supertraits {
        let TypeParamBound::Trait(mut b) = bound else {
            return Err(Error::new_spanned(bound, "expected a service"));
        };
        traits.push(quote!(#b));
        let last = b.path.segments.last_mut().ok_or_else(|| Error::new_spanned(name, "expected service"))?;
        last.ident = format_ident!("{}Service", last.ident);
        modules.push(b.path);
    }
    let limits = match (open, read) {
        (Some(open), Some(read)) => quote!((#open, #read)),
        (None, None) => quote!({
            const {
                assert!(!(false #(|| #modules::SUBSCRIPTIONS)*), "specify both subscription timeouts");
            }
            (::std::time::Duration::ZERO, ::std::time::Duration::ZERO)
        }),
        _ => return Err(Error::new_spanned(name, "specify both subscription timeouts")),
    };
    Ok(quote! {
        #(#docs)* #vis struct #name;
        #direction
        impl #name {
            #vis fn spec() -> ::rrpc::Spec {
                let (open_timeout, read_timeout) = #limits;
                let mut methods = Vec::new();
                #(methods.extend(#modules::methods());)*
                ::rrpc::Spec {profile: #wire, caller: #caller, direction: stringify!(#name), methods, open_timeout, read_timeout}
            }
            #vis fn client(link: impl ::rrpc::Link) -> ::rrpc::Client { ::rrpc::Client::new(Self::spec(), link) }
            #vis fn server<H: #(#traits)+*>(handler: H) -> ::rrpc::Router {
                let mut router = ::rrpc::Router::new(Self::spec());
                let handler = ::std::sync::Arc::new(handler);
                #(#modules::register(&mut router, handler.clone());)*
                router
            }
        }
    })
}

struct Options {
    wire: TokenStream,
    direction: TokenStream,
    caller: TokenStream,
    open: Option<Expr>,
    read: Option<Expr>,
}

fn options(args: TokenStream, name: &syn::Ident) -> Result<Options> {
    let mut profile: Option<syn::Path> = None;
    let mut caller: Option<Expr> = None;
    let mut open: Option<Expr> = None;
    let mut read: Option<Expr> = None;
    syn::meta::parser(|meta| {
        if meta.path.is_ident("profile") && profile.is_none() {
            profile = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("caller") && caller.is_none() {
            caller = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("subscription_open_timeout") && open.is_none() {
            open = Some(meta.value()?.parse()?);
        } else if meta.path.is_ident("subscription_read_timeout") && read.is_none() {
            read = Some(meta.value()?.parse()?);
        } else {
            return Err(meta.error("unexpected or repeated protocol option"));
        }
        Ok(())
    })
    .parse2(args)?;
    let (wire, direction) = if let Some(profile) = profile {
        (
            quote!(Some(<#profile as ::rrpc::Profile>::WIRE)),
            quote! {
                impl ::rrpc::Direction for #name {
                    type Profile = #profile;
                    fn spec() -> ::rrpc::Spec { Self::spec() }
                }
            },
        )
    } else {
        if let Some(caller) = caller {
            return Err(Error::new_spanned(caller, "caller requires a profile"));
        }
        (quote!(None), TokenStream::new())
    };
    let caller = caller.map_or_else(|| quote!(None), |side| quote!(Some(#side)));
    Ok(Options { wire, direction, caller, open, read })
}

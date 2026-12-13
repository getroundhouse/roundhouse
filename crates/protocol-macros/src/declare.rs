use heck::ToUpperCamelCase;
use proc_macro2::TokenStream;
use quote::format_ident;
use syn::ext::IdentExt as _;
use syn::{Attribute, Error, FnArg, Ident, ItemTrait, Result, ReturnType, Safety, TraitItem, Type, Visibility};

pub(crate) struct Protocol {
    pub name: Ident,
    pub visibility: Visibility,
    pub docs: Vec<Attribute>,
    pub asks: bool,
    pub methods: Vec<Method>,
}

pub(crate) struct Method {
    pub name: Ident,
    pub variant: Ident,
    pub docs: Vec<Attribute>,
    pub route: Ident,
    pub input: Type,
    pub unit: bool,
    pub reply: Type,
    pub item: Option<Type>,
}

pub(crate) fn protocol(args: TokenStream, input: TokenStream) -> Result<Protocol> {
    let asks = !args.is_empty();
    if asks && syn::parse2::<Ident>(args.clone())? != "asks" {
        return Err(Error::new_spanned(args, "expected #[protocol] or #[protocol(asks)]"));
    }
    let declaration: ItemTrait = syn::parse2(input)?;
    if !declaration.generics.params.is_empty()
        || declaration.generics.where_clause.is_some()
        || declaration.unsafety.is_some()
        || !declaration.supertraits.is_empty()
        || declaration.modifiers.auto_token.is_some()
    {
        return Err(Error::new_spanned(declaration.ident, "expected a plain protocol trait"));
    }
    for attr in &declaration.attrs {
        if !attr.path().is_ident("doc") {
            return Err(Error::new_spanned(attr, "unexpected protocol attribute"));
        }
    }
    let methods = declaration.items.into_iter().map(method).collect::<Result<_>>()?;
    Ok(Protocol { name: declaration.ident, visibility: declaration.vis, docs: declaration.attrs, asks, methods })
}

fn method(item: TraitItem) -> Result<Method> {
    let TraitItem::Fn(function) = item else {
        return Err(Error::new_spanned(item, "a protocol contains method signatures"));
    };
    let sig = function.sig;
    if function.default.is_some()
        || sig.constness.is_some()
        || sig.asyncness.is_some()
        || !matches!(sig.safety, Safety::Default)
        || sig.abi.is_some()
        || sig.variadic.is_some()
        || !sig.generics.params.is_empty()
        || sig.generics.where_clause.is_some()
    {
        return Err(Error::new_spanned(sig, "expected fn method(request: Input) -> Reply;"));
    }
    let mut inputs = sig.inputs.into_iter();
    let (Some(FnArg::Typed(input)), None) = (inputs.next(), inputs.next()) else {
        return Err(Error::new_spanned(sig.ident, "expected exactly one request argument and no self"));
    };
    let ReturnType::Type(_, output) = sig.output else {
        return Err(Error::new_spanned(sig.ident, "give the reply type explicitly, even for ()"));
    };
    let (docs, routes): (Vec<_>, Vec<_>) = function.attrs.into_iter().partition(|attr| attr.path().is_ident("doc"));
    let [route] = routes.as_slice() else {
        return Err(Error::new_spanned(sig.ident, "choose one #[call(...)] or #[subscription(...)]"));
    };
    let Routing { route, unit, ack } = routing(route)?;
    let (reply, item) = match ack {
        Some(ack) => (ack, Some(*output)),
        None => (*output, None),
    };
    let name = sig.ident.unraw();
    let mut variant = syn::parse_str::<Ident>(&name.to_string().to_upper_camel_case())
        .map_err(|_| Error::new_spanned(&name, "the method name must give a valid enum variant"))?;
    variant.set_span(name.span());
    Ok(Method { name, variant, docs, route, input: *input.ty, unit, reply, item })
}

struct Routing {
    route: Ident,
    unit: bool,
    ack: Option<Type>,
}

fn routing(attr: &Attribute) -> Result<Routing> {
    let subscription = attr.path().is_ident("subscription");
    if !subscription && !attr.path().is_ident("call") {
        return Err(Error::new_spanned(attr, "expected #[call(...)] or #[subscription(...)]"));
    }
    let mut route = None;
    let mut unit = false;
    let mut ack = None;
    attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("stream") && route.is_none() {
            let stream: Ident = meta.value()?.parse()?;
            route = Some(match stream.to_string().as_str() {
                "control" => format_ident!("Ordered"),
                _ if subscription => return Err(meta.error("subscriptions change on the control stream")),
                "independent" => format_ident!("Call"),
                "transfer" => format_ident!("Transfer"),
                _ => return Err(meta.error("expected control, independent or transfer")),
            });
        } else if meta.path.is_ident("unit") && !unit {
            unit = true;
        } else if subscription && meta.path.is_ident("ack") && ack.is_none() {
            ack = Some(meta.value()?.parse()?);
        } else {
            return Err(meta.error("unexpected or repeated method option"));
        }
        Ok(())
    })?;
    let route = route.ok_or_else(|| Error::new_spanned(attr, "choose a stream"))?;
    if subscription && ack.is_none() {
        ack = Some(syn::parse_quote!(()));
    }
    Ok(Routing { route, unit, ack })
}

#[cfg(test)]
mod tests {
    use quote::quote;

    use super::protocol;

    #[test]
    fn every_method_selects_one_stream() {
        for attr in [
            quote!(#[call()]),
            quote!(#[call(stream = control, stream = transfer)]),
            quote!(#[subscription(stream = independent)]),
        ] {
            let declaration = quote!(pub trait Client { #attr fn read(request: Read) -> Reply; });
            assert!(protocol(quote!(), declaration).is_err(), "accepted {attr}");
        }
    }

    #[test]
    fn a_method_needs_one_route_and_one_request() {
        for method in [
            quote!(
                fn list(request: List) -> Items;
            ),
            quote!(
                #[call(stream = independent)]
                #[call(stream = transfer)]
                fn list(request: List) -> Items;
            ),
            quote!(
                #[call(stream = independent)]
                fn list(&self, request: List) -> Items;
            ),
            quote!(
                #[call(stream = independent)]
                fn list(request: List, extra: Item) -> Items;
            ),
            quote!(
                #[call(stream = independent, ack = Received)]
                fn list(request: List) -> Items;
            ),
            quote!(
                #[call(stream = independent)]
                fn list(request: List) -> Items {
                    todo!()
                }
            ),
        ] {
            let declaration = quote!(pub trait Client { #method });
            assert!(protocol(quote!(), declaration).is_err(), "accepted {method}");
        }
    }
}

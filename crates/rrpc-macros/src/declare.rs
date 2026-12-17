use proc_macro2::TokenStream;
use quote::quote;
use syn::{Error, Expr, FnArg, GenericArgument, Ident, Pat, PathArguments, Result, ReturnType, TraitItem, Type};

pub(crate) struct Method {
    pub name: Ident,
    pub args: Vec<Ident>,
    pub inputs: Vec<Type>,
    pub docs: Vec<syn::Attribute>,
    pub output: Type,
    pub kind: TokenStream,
    pub timeout: TokenStream,
    pub response: TokenStream,
    pub reader: Option<TokenStream>,
    pub refusal: bool,
    pub dedup: bool,
    pub key: Option<Expr>,
    pub order: Option<TokenStream>,
    pub events: Option<TokenStream>,
}

#[derive(Default)]
struct Options {
    timeout: Option<Expr>,
    retry: Option<Ident>,
    processing: Option<Ident>,
    key: Option<Expr>,
    order: Option<Expr>,
}

impl Method {
    pub(crate) fn parse(item: TraitItem, service: &Ident) -> Result<Self> {
        let TraitItem::Fn(function) = item else {
            return Err(Error::new_spanned(item, "expected method declaration"));
        };
        let sig = function.sig;
        if function.default.is_some()
            || !sig.generics.params.is_empty()
            || sig.asyncness.is_some()
            || sig.constness.is_some()
            || sig.abi.is_some()
            || !matches!(sig.safety, syn::Safety::Default)
            || sig.variadic.is_some()
            || sig.generics.where_clause.is_some()
        {
            return Err(Error::new_spanned(sig, "expected a plain method signature"));
        }
        let (docs, attrs): (Vec<_>, Vec<_>) = function.attrs.into_iter().partition(|a| a.path().is_ident("doc"));
        let [attr] = attrs.as_slice() else {
            return Err(Error::new_spanned(sig.ident, "expected one rpc or subscription attribute"));
        };
        let mut args = Vec::new();
        let mut inputs = Vec::new();
        for input in sig.inputs {
            let FnArg::Typed(arg) = input else {
                return Err(Error::new_spanned(input, "omit the receiver"));
            };
            let Pat::Ident(binding) = *arg.pat else {
                return Err(Error::new_spanned(arg.pat, "name each input"));
            };
            args.push(binding.ident);
            inputs.push(*arg.ty);
        }
        let ReturnType::Type(_, output) = sig.output else {
            return Err(Error::new_spanned(sig.ident, "specify a return type"));
        };
        let mut method = Self {
            name: sig.ident,
            args,
            inputs,
            docs,
            output: *output,
            kind: quote!(),
            timeout: quote!(None),
            response: quote!(),
            reader: None,
            refusal: false,
            dedup: false,
            key: None,
            order: None,
            events: None,
        };
        if attr.path().is_ident("rpc") {
            method.rpc(options(attr, false)?)?;
        } else if attr.path().is_ident("subscription") {
            method.subscription(options(attr, true)?, service)?;
        } else {
            return Err(Error::new_spanned(attr, "expected rpc or subscription"));
        }
        Ok(method)
    }

    fn rpc(&mut self, opts: Options) -> Result<()> {
        let (outer, args) = arguments(&self.output)?;
        let [value] = args.as_slice() else {
            return Err(Error::new_spanned(&self.output, "expected Command<T> or Query<T>"));
        };
        if outer != "Command" && outer != "Query" {
            return Err(Error::new_spanned(outer, "expected Command or Query"));
        }
        let timeout = opts.timeout.ok_or_else(|| Error::new_spanned(&self.name, "missing timeout"))?;
        let retry = match opts.retry.as_ref().map(ToString::to_string).as_deref() {
            Some("safe") => quote!(Safe),
            Some("never") => quote!(Never),
            Some("deduplicated") if outer == "Command" => {
                self.dedup = true;
                quote!(Deduplicated)
            }
            _ => return Err(Error::new_spanned(&self.name, "missing or invalid retry policy")),
        };
        if opts.key.is_some() && !self.dedup {
            return Err(Error::new_spanned(&self.name, "key requires deduplicated"));
        }
        self.kind = quote!(::rrpc::Kind::#outer(::rrpc::Retry::#retry));
        self.timeout = quote!(Some(#timeout));
        self.response = quote!(#value);
        self.key = opts.key;
        self.order = ordering(opts.order)?;
        Ok(())
    }

    fn subscription(&mut self, opts: Options, service: &Ident) -> Result<()> {
        let (outer, args) = arguments(&self.output)?;
        let (recovery, values, refused) = if outer == "Admission" {
            let [inner, reason] = args.as_slice() else {
                return Err(Error::new_spanned(&self.output, "expected Admission<Recovery, Reason>"));
            };
            let (recovery, values) = arguments(inner)?;
            (recovery, values, Some(reason))
        } else {
            (outer, args, None)
        };
        let (s, u, finite) = match (recovery.to_string().as_str(), values.as_slice()) {
            ("Snapshot", [s]) => (s, quote!(()), quote!(,false)),
            ("State" | "Live" | "Events", [s, u]) => (s, quote!(#u), quote!()),
            _ => {
                return Err(Error::new_spanned(
                    &self.output,
                    "expected Snapshot<S>, State<S, U>, Live<S, U> or Events<E, P>",
                ));
            }
        };
        if let Some(timeout) = opts.timeout {
            self.timeout = quote!(Some(#timeout));
        }
        let (response, read, admitted) = if recovery == "Events" {
            let processing = match opts.processing.as_ref().map(ToString::to_string).as_deref() {
                None | Some("best_effort" | "at_most_once") if opts.order.is_some() => {
                    return Err(Error::new_spanned(&self.name, "ordered events require at_least_once or exactly_once"));
                }
                None | Some("best_effort") => quote!(BestEffort),
                Some("at_most_once") => quote!(AtMostOnce),
                Some("at_least_once") => quote!(AtLeastOnce),
                Some("exactly_once") => quote!(ExactlyOnce),
                _ => return Err(Error::new_spanned(recovery, "unknown processing policy")),
            };
            self.kind = quote!(::rrpc::Kind::Events(::rrpc::Processing::#processing));
            let order = ordering(opts.order)?.map_or_else(|| quote!(None), |order| quote!(Some(|item: &#s| #order)));
            let id = format!("{service}.{}", self.name);
            self.events = Some(quote! {
                ->::rrpc::EventPolicy<#s>{
                    ::rrpc::EventPolicy{method:#id,processing: ::rrpc::Processing::#processing,ordering:#order}
                }
            });
            (quote!(EventFeed), quote!(EventRead), quote!(AdmittedEvents))
        } else {
            if opts.processing.is_some() || opts.order.is_some() {
                return Err(Error::new_spanned(recovery, "only Events takes processing or timeline ordering"));
            }
            self.kind = quote!(::rrpc::Kind::#recovery);
            (quote!(Feed), quote!(Read), quote!(AdmittedRead))
        };
        self.response = quote!(::rrpc::#response<#s,#u>);
        if let Some(r) = refused {
            self.refusal = true;
            let result = &self.response;
            self.response = quote!(::rrpc::Admission<#result,#r>);
            self.reader = Some(quote!(::rrpc::#admitted<#s,#u,#r #finite>));
        } else {
            self.reader = Some(quote!(::rrpc::#read<#s,#u #finite>));
        }
        Ok(())
    }
}

fn options(attr: &syn::Attribute, subscription: bool) -> Result<Options> {
    let mut opts = Options::default();
    if matches!(attr.meta, syn::Meta::Path(_)) {
        return Ok(opts);
    }
    attr.parse_nested_meta(|m| {
        if opts.timeout.is_none() && m.path.is_ident(if subscription { "read_timeout" } else { "timeout" }) {
            opts.timeout = Some(m.value()?.parse()?);
        } else if !subscription && m.path.is_ident("retry") && opts.retry.is_none() {
            opts.retry = Some(m.value()?.parse()?);
        } else if !subscription && m.path.is_ident("key") && opts.key.is_none() {
            opts.key = Some(m.value()?.parse()?);
        } else if subscription && m.path.is_ident("processing") && opts.processing.is_none() {
            opts.processing = Some(m.value()?.parse()?);
        } else if m.path.is_ident("ordering") && opts.order.is_none() {
            opts.order = Some(m.value()?.parse()?);
        } else {
            return Err(m.error("unexpected or repeated method option"));
        }
        Ok(())
    })?;
    Ok(opts)
}

fn arguments(ty: &Type) -> Result<(&Ident, Vec<&Type>)> {
    let expected = || Error::new_spanned(ty, "expected a parameterized marker type");
    let Type::Path(path) = ty else {
        return Err(expected());
    };
    let segment = path.path.segments.last().ok_or_else(expected)?;
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return Err(expected());
    };
    let values = args
        .args
        .iter()
        .map(|arg| {
            let GenericArgument::Type(value) = arg else {
                return Err(expected());
            };
            Ok(value)
        })
        .collect::<Result<_>>()?;
    Ok((&segment.ident, values))
}

fn ordering(order: Option<Expr>) -> Result<Option<TokenStream>> {
    if let Some(expr) = order {
        let Expr::Call(domain) = expr else {
            return Err(Error::new_spanned(expr, "expected Domain(key)"));
        };
        let Expr::Path(path) = *domain.func else {
            return Err(Error::new_spanned(domain.func, "expected an ordering domain"));
        };
        let mut keys = domain.args.into_iter();
        let (Some(key), None) = (keys.next(), keys.next()) else {
            return Err(Error::new_spanned(path, "expected exactly one key"));
        };
        return Ok(Some(quote!(::rrpc::order::<#path>(&#key))));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use syn::{Ident, parse_quote};

    use super::Method;

    #[test]
    fn strict_steps_require_retained_predecessors() {
        let service = parse_quote!(Press);
        for (policy, retained) in
            [("best_effort", false), ("at_most_once", false), ("at_least_once", true), ("exactly_once", true)]
        {
            let processing = Ident::new(policy, proc_macro2::Span::call_site());
            let independent = parse_quote! {
                #[subscription(processing = #processing)]
                fn output() -> Events<u64, u64>;
            };
            assert!(Method::parse(independent, &service).is_ok());
            let ordered = parse_quote! {
                #[subscription(processing = #processing, ordering = Edition(*item))]
                fn output() -> Events<u64, u64>;
            };
            assert_eq!(Method::parse(ordered, &service).is_ok(), retained, "{policy}");
        }
        let implicit = parse_quote! {
            #[subscription(ordering = Edition(*item))]
            fn output() -> Events<u64, u64>;
        };
        assert!(Method::parse(implicit, &service).is_err());
    }
}

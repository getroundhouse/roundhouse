use proc_macro2::TokenStream;
use quote::quote;
use syn::{Error, Fields, ItemEnum, LitInt, Result};

/// Consume unfamiliar variants here. Letting a decode error escape into an enclosing optional
/// field can drop a restriction or leave a list half read.
pub(crate) fn expand(input: TokenStream, unknown: &TokenStream) -> Result<TokenStream> {
    let item: ItemEnum = syn::parse2(input)?;
    let name = &item.ident;
    let mut cases = Vec::new();
    for variant in &item.variants {
        let id = &variant.ident;
        let number = variant
            .attrs
            .iter()
            .find(|a| a.path().is_ident("n"))
            .ok_or_else(|| Error::new_spanned(id, "expected #[n(number)]"))?
            .parse_args::<LitInt>()?;
        if matches!(variant.fields, Fields::Unit) {
            cases.push(quote!(#number => { d.decode_with::<_, Empty>(ctx)?; Self::#id }));
            continue;
        }
        // Let minicbor derive the same numbered map reader it uses for a closed variant.
        let mut fields = variant.fields.clone();
        for field in &mut fields {
            field.attrs.retain(|a| a.path().is_ident("n") || a.path().is_ident("cbor"));
        }
        let end = matches!(fields, Fields::Unnamed(_)).then(|| quote!(;));
        let members = fields.members();
        cases.push(quote! {
            #number => {
                #[derive(::rrpc::minicbor::Decode)]
                #[cbor(map, crate = "::rrpc::minicbor")]
                struct Payload #fields #end
                let p: Payload = d.decode_with(ctx)?;
                Self::#id { #(#members: p.#members),* }
            }
        });
    }
    Ok(quote! {
        #[derive(::rrpc::minicbor::Encode)]
        #[cbor(map, crate = "::rrpc::minicbor")]
        #item

        impl<'bytes, C> ::rrpc::minicbor::Decode<'bytes, C> for #name {
            fn decode(d: &mut ::rrpc::minicbor::Decoder<'bytes>, ctx: &mut C)
                -> ::core::result::Result<Self, ::rrpc::minicbor::decode::Error>
            {
                #[derive(::rrpc::minicbor::Decode)]
                #[cbor(map, crate = "::rrpc::minicbor")]
                struct Empty {}

                if d.array()? != Some(2) {
                    return Err(::rrpc::minicbor::decode::Error::message("expected a numbered variant and payload"));
                }
                Ok(match d.i64()? {
                    #(#cases,)*
                    _ => { d.decode_with::<_, Empty>(ctx)?; #unknown }
                })
            }
        }
    })
}

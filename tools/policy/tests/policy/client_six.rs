use std::collections::BTreeSet;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

#[test]
fn client_six_only_loses_methods() {
    let source = include_str!("../../../../crates/protocol/src/client/request.rs");
    let methods = client_methods(source);
    let remaining: BTreeSet<_> = include_str!("client_six.txt").lines().map(str::to_owned).collect();
    let added: Vec<_> = methods.difference(&remaining).collect();
    let retired: Vec<_> = remaining.difference(&methods).collect();
    assert!(
        added.is_empty() && retired.is_empty(),
        "Declare new client calls as rRPC services in protocol (docs/principles/protocol.md).\n\
         Added or restored Client 6 methods: {added:?}\nRemove retired names from client_six.txt: {retired:?}"
    );
}

fn client_methods(source: &str) -> BTreeSet<String> {
    let tokens: Vec<_> = source.parse::<TokenStream>().unwrap().into_iter().collect();
    let body = tokens
        .windows(3)
        .find_map(|items| match items {
            [TokenTree::Ident(keyword), TokenTree::Ident(name), TokenTree::Group(body)]
                if keyword == "trait" && name == "Client" && body.delimiter() == Delimiter::Brace =>
            {
                Some(body.stream())
            }
            _ => None,
        })
        .expect("expected the Client 6 protocol trait");
    body.into_iter()
        .collect::<Vec<_>>()
        .windows(2)
        .filter_map(|items| match items {
            [TokenTree::Ident(keyword), TokenTree::Ident(name)] if keyword == "fn" => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn only_methods_in_the_client_trait_count() {
    let methods = client_methods(
        r#"
        fn helper() {}
        pub trait Client {
            #[doc = "fn removed()"]
            #[subscription(stream = control)]
            fn follow(request: Follow) -> Frame;
            fn edit(request: Edit) -> Reply;
        }
    "#,
    );
    assert_eq!(methods, BTreeSet::from(["edit".to_owned(), "follow".to_owned()]));
}

use std::collections::BTreeSet;

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

#[test]
fn client_six_only_loses_methods_and_settings() {
    let mut names = client_methods(include_str!("../../../../crates/protocol/src/client/request.rs"));
    names.extend(settings_fields(include_str!("../../../../crates/protocol/src/model/hub_settings.rs")));
    let remaining: BTreeSet<_> = include_str!("client_six.txt").lines().map(str::to_owned).collect();
    let added: Vec<_> = names.difference(&remaining).collect();
    let retired: Vec<_> = remaining.difference(&names).collect();
    assert!(
        added.is_empty() && retired.is_empty(),
        "Use Client 7 for new calls and settings. Keep storage-only fields in the hub (docs/principles/protocol.md).\n\
         Added or restored in Client 6: {added:?}\nRemove retired names from client_six.txt: {retired:?}"
    );
}

fn body(source: &str, kind: &str, item: &str) -> Vec<TokenTree> {
    let tokens: Vec<_> = source.parse::<TokenStream>().unwrap().into_iter().collect();
    tokens
        .windows(3)
        .find_map(|items| match items {
            [TokenTree::Ident(keyword), TokenTree::Ident(name), TokenTree::Group(body)]
                if keyword == kind && name == item && body.delimiter() == Delimiter::Brace =>
            {
                Some(body.stream().into_iter().collect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected the Client 6 {kind} {item}"))
}

fn client_methods(source: &str) -> BTreeSet<String> {
    body(source, "trait", "Client")
        .windows(2)
        .filter_map(|items| match items {
            [TokenTree::Ident(keyword), TokenTree::Ident(name)] if keyword == "fn" => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

fn settings_fields(source: &str) -> BTreeSet<String> {
    body(source, "struct", "HubSettings")
        .windows(2)
        .filter_map(|items| match items {
            [TokenTree::Ident(field), TokenTree::Punct(colon)]
                if colon.as_char() == ':' && colon.spacing() == Spacing::Alone =>
            {
                Some(format!("HubSettings.{field}"))
            }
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

#[test]
fn even_an_optional_setting_extends_the_record() {
    let fields = settings_fields(
        r#"
        pub struct Other { pub ignored: bool }
        pub struct HubSettings {
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub channel: Option<updates::Channel>,
            pub rev: Rev,
        }
    "#,
    );
    assert_eq!(fields, BTreeSet::from(["HubSettings.channel".to_owned(), "HubSettings.rev".to_owned()]));
}

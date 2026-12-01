//! Where metadata is looked for, in MCP's order.

use url::Url;

pub(super) fn of_server(server: &Url) -> Vec<Url> {
    let suffix = "oauth-protected-resource";
    let root = inserted(&root_of(server), suffix);
    let own = inserted(server, suffix);
    if own == root { vec![root] } else { vec![own, root] }
}

pub(super) fn of_authorization_server(issuer: &Url) -> Vec<Url> {
    let openid = "openid-configuration";
    let mut addresses = vec![inserted(issuer, "oauth-authorization-server"), inserted(issuer, openid)];
    let path = issuer.path().trim_end_matches('/');
    if !path.is_empty() {
        let mut appended = issuer.clone();
        appended.set_path(&format!("{path}/.well-known/{openid}"));
        addresses.push(appended);
    }
    addresses
}

pub(super) fn root_of(url: &Url) -> Url {
    let mut root = url.clone();
    root.set_path("");
    root.set_query(None);
    root
}

fn inserted(url: &Url, suffix: &str) -> Url {
    let mut inserted = url.clone();
    inserted.set_path(&format!("/.well-known/{suffix}{}", url.path().trim_end_matches('/')));
    inserted
}

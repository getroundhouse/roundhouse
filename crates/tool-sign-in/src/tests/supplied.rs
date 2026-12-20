use protocol::client::mcp_oauth::ClientSecret;
use protocol::model::ToolScopes;
use url::Url;

use super::{CLIENT, REDIRECT};
use crate::{ClientId, Found, Issuer, RedirectUri, Renewal, Returned, Script, StandIn, ToolSignIn, Way};

async fn verified(method: &'static str) -> (ToolSignIn, StandIn, Way, ClientId) {
    let server =
        StandIn::with(Script { client_documents: false, client_auth_methods: Some(vec![method]), ..Script::default() })
            .await;
    let client = ToolSignIn::new(CLIENT);
    let Found::SignIn(way) = client.discover(&server.server()).await.unwrap() else { panic!() };
    let id = ClientId::given(&server.register_client(REDIRECT.into())).unwrap();
    (client, server, *way, id)
}

#[tokio::test]
async fn code_and_refresh_use_the_same_authentication_method_and_never_put_a_secret_on_the_page() {
    for method in ["none", "client_secret_basic", "client_secret_post"] {
        let (client, server, way, id) = verified(method).await;
        let secret = (method != "none").then(|| ClientSecret::new("private-value"));
        let app = way.supplied(id.clone(), secret.clone()).unwrap();
        let started = client.begin(way, app, ToolScopes::of(["read"]), RedirectUri::parse(REDIRECT).unwrap()).unwrap();
        assert!(!started.page.as_str().contains("private-value"));
        let returned = server.visit(&started.page);
        let signed = client.finish(&started.pending, Returned::of_query(&returned)).await.unwrap();
        let serialized = serde_json::to_string(&signed.renewable).unwrap();
        assert!(!serialized.contains("private-value"));
        let refresh = signed.granted.refresh.unwrap();
        let renewed = client.renew_with(&signed.renewable, &refresh, secret.as_ref()).await.unwrap();
        assert!(matches!(renewed, Renewal::Renewed(_)));
        let exchanges = server.asked_for("POST /token");
        assert_eq!(exchanges.len(), 2);
        for call in exchanges {
            if method == "client_secret_basic" {
                assert!(call.headers["authorization"].to_str().unwrap().starts_with("Basic "));
                assert!(call.form("client_id").is_none() && call.form("client_secret").is_none());
            } else {
                assert!(!call.headers.contains_key("authorization"));
                assert_eq!(call.form("client_id").as_deref(), Some(id.as_str()));
                assert_eq!(call.form("client_secret").as_deref(), secret.as_ref().map(ClientSecret::as_str));
            }
        }
    }
}

#[tokio::test]
async fn only_slack_can_use_public_pkce_despite_only_advertising_post() {
    let (_, _, mut way, id) = verified("client_secret_post").await;
    assert!(way.supplied(id.clone(), None).is_none());
    way.issuer = Issuer::new("https://mcp.slack.com/tenant");
    assert!(way.supplied(id.clone(), None).is_none());
    way.issuer = Issuer::new("https://mcp.slack.com");
    assert!(way.supplied(id, None).is_some());
}

#[tokio::test]
async fn google_requests_offline_consent_and_a_supplied_client_requires_the_exact_callback_and_issuer() {
    let (client, _, mut way, id) = verified("client_secret_post").await;
    way.issuer = Issuer::new("https://accounts.google.com");
    let app = way.supplied(id, Some(ClientSecret::new("synthetic"))).unwrap();
    let begin =
        |way, uri: &str| client.begin(way, app.clone(), ToolScopes::of(["read"]), RedirectUri::parse(uri).unwrap());
    let started = begin(way.clone(), REDIRECT).unwrap();
    let page = Url::parse(started.page.as_str()).unwrap();
    assert!(page.query_pairs().any(|(k, v)| k == "access_type" && v == "offline"));
    assert!(page.query_pairs().any(|(k, v)| k == "prompt" && v == "consent"));
    assert!(begin(way.clone(), "http://127.0.0.1:17868/callback").is_err());
    way.issuer = Issuer::new("https://accounts.google.com/");
    assert!(begin(way, REDIRECT).is_err());
}

#[tokio::test]
async fn slack_can_reject_a_client_or_a_refresh_token_with_http_success() {
    use serde_json::json;

    let (client, server, way, id) = verified("client_secret_post").await;
    let error = |name: &str| server.change(|s| s.token_answer = Some(json!({"ok": false, "error": name})));
    let secret = Some(ClientSecret::new("synthetic"));
    let app = way.supplied(id, secret.clone()).unwrap();
    let attempt = || async {
        let redirect = RedirectUri::parse(REDIRECT).unwrap();
        let started = client.begin(way.clone(), app.clone(), ToolScopes::of(["read"]), redirect).unwrap();
        let returned = server.visit(&started.page);
        client.finish(&started.pending, Returned::of_query(&returned)).await
    };
    for name in ["invalid_client_id", "bad_client_secret"] {
        error(name);
        assert!(attempt().await.unwrap_err().is_invalid_client());
    }
    server.change(|s| {
        s.token_answer = Some(json!({
            "ok": true, "token_type": "Bearer", "access_token": "access", "refresh_token": "refresh"
        }));
    });
    let signed = attempt().await.unwrap();
    let refresh = signed.granted.refresh.unwrap();
    error("invalid_refresh_token");
    let renewal = client.renew_with(&signed.renewable, &refresh, secret.as_ref()).await.unwrap();
    assert!(matches!(renewal, Renewal::SignInAgain(_)));
}

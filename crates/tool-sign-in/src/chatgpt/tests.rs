use std::collections::HashMap;

use http::Response;
use http_body_util::Full;
use hyper::body::Bytes;
use serde_json::{Value, json};
use tool_server_http::StandIn;
use url::{Url, form_urlencoded};

use super::authorization::RESOURCE;
use super::identity::Keys;
use super::session::Issuer;
use super::{Error, Pending, Registration, Session};
use crate::signing_in::challenge_of;
use crate::tests::{CLIENT, REDIRECT};
use crate::{ClientId, Failure, RedirectUri, Returned, SignInState, ToolSignIn};

type Pairs = HashMap<String, String>;

fn attempt(saved: Option<Registration>) -> (Pending, Pairs) {
    let uri = RedirectUri::parse(REDIRECT).unwrap();
    let (pending, page) = Pending::begin("urn:uuid:synthetic", uri, saved).unwrap();
    let url = Url::parse(page.as_str()).unwrap();
    assert_eq!(url.origin().ascii_serialization(), "https://auth.openai.com");
    assert_eq!(url.path(), "/api/accounts/authorize");
    (pending, url.query_pairs().into_owned().collect())
}

#[test]
fn a_callback_belongs_to_one_attempt_and_one_registration() {
    let (pending, page) = attempt(None);
    assert_eq!(page["client_id"], "dynamic_agent_client");
    assert_eq!(page["agent_name_hint"], "Roundhouse");
    assert_eq!(page["code_challenge"], challenge_of(&pending.verifier));
    assert_eq!(page["code_challenge_method"], "S256");
    assert_eq!(page["resource"], RESOURCE);
    assert_eq!(page["redirect_uri"], REDIRECT);
    assert_eq!(page["ext_agent_host_id"], "urn:uuid:synthetic");
    assert!(!page.contains_key("prompt"));
    assert_ne!(page["state"], page["nonce"]);
    assert!(page["scope"].split_ascii_whitespace().any(|s| s == "chatgpt.tokens.use.direct"));
    let back = |extra: &str| Returned::of_query(&format!("state={}&code=made-up{extra}", page["state"]));
    for extra in [
        "",
        "&client_id=dynamic_agent_client",
        "&client_id=a&client_id=b",
        "&client_id=c&code=twice",
        "&client_id=c&state=another",
        "&client_id=c&iss=https://example.invalid",
        "&client_id=c&error=access_denied",
    ] {
        assert!(pending.checked(back(extra)).is_err(), "{extra}");
    }
    let (client, _) = pending.checked(back("&client_id=issued")).unwrap();
    let saved = Registration { client, subject: "s".into(), email: "me@example.invalid".into() };
    let (returning, again) = attempt(Some(saved));
    for name in ["state", "code_challenge", "nonce"] {
        assert_ne!(page[name], again[name]);
    }
    assert_eq!(again["client_id"], "issued");
    assert!(!again.contains_key("agent_name_hint"));
    assert!(matches!(returning.checked(back("")), Err(Error::SignIn(Failure::WrongState))));
    let next = |extra: &str| Returned::of_query(&format!("state={}&code=another{extra}", again["state"]));
    assert_eq!(returning.checked(next("")).unwrap().0.as_str(), "issued");
    assert!(matches!(returning.checked(next("&client_id=other")), Err(Error::DifferentAccount)));
}

#[test]
fn an_account_and_workspace_survive_a_change_of_email_but_an_email_cannot_identify_either() {
    let original = Registration {
        client: ClientId::given("workspace-a").unwrap(),
        subject: "person".into(),
        email: "ada@example.invalid".into(),
    };
    let renamed = Registration { email: "new@example.invalid".into(), ..original.clone() };
    let other = Registration { subject: "other".into(), ..original.clone() };
    let workspace = Registration { client: ClientId::given("workspace-b").unwrap(), ..original.clone() };
    assert!(original.same_account(&renamed));
    assert!(!original.same_account(&other));
    assert!(!original.same_account(&workspace));
}

#[test]
fn a_refusal_can_only_end_the_right_attempt() {
    let (pending, page) = attempt(None);
    let refusal = |state: &str| Returned::of_query(&format!("state={state}&error=access_denied"));
    assert!(matches!(pending.checked(refusal("wrong")), Err(Error::SignIn(Failure::WrongState))));
    assert!(matches!(pending.checked(refusal(&page["state"])), Err(Error::SignIn(Failure::RefusedByPerson))));
}

#[test]
fn a_signature_covers_the_identity_for_this_client_and_attempt_only() {
    let mut published = keys();
    published["keys"].as_array_mut().unwrap().push(json!({"kid":"another","kty":"EC","alg":"ES256","use":"sig"}));
    let keys: Keys = serde_json::from_value(published).unwrap();
    let verify = |jwt: &str, client: &str, nonce: &str, now| {
        keys.identify(jwt, ClientId::given(client).unwrap(), &SignInState::new(nonce), now)
    };
    assert!(verify(ID, "issued", "attempt", 1000).is_some());
    assert!(verify(ID, "other", "attempt", 1000).is_none());
    assert!(verify(ID, "issued", "wrong", 1000).is_none());
    assert!(verify(ID, "issued", "attempt", 100_000).is_none());
    let mut altered = ID.to_string();
    let signature = ID.rfind('.').unwrap() + 1;
    altered.replace_range(signature..=signature, if ID.as_bytes()[signature] == b'A' { "B" } else { "A" });
    assert!(verify(&altered, "issued", "attempt", 1000).is_none());
}

fn reply(body: &Value) -> Response<Full<Bytes>> {
    Response::new(Full::new(Bytes::from(body.to_string())))
}

fn callback() -> (Pending, Returned) {
    let (mut pending, page) = attempt(None);
    pending.nonce = SignInState::new("attempt");
    let returned = Returned::of_query(&format!("state={}&client_id=issued&code=payload", page["state"]));
    (pending, returned)
}

fn issuer<'a>(stand: &StandIn, http: &'a ToolSignIn) -> Issuer<'a> {
    Issuer { origin: Url::parse(&format!("http://127.0.0.1:{}", stand.port)).unwrap(), http }
}

#[tokio::test]
async fn exchanging_renewing_and_revoking_use_the_issued_client_and_the_latest_secret() {
    let stand = StandIn::answering(|ask| match ask.path.as_str() {
        "/.well-known/jwks.json" => reply(&keys()),
        "/api/accounts/oauth/token" => {
            let form: Pairs = form_urlencoded::parse(&ask.body).into_owned().collect();
            assert_eq!(form["client_id"], "issued");
            assert_eq!(form["resource"], RESOURCE);
            match form["grant_type"].as_str() {
                "authorization_code" => {
                    assert_eq!(form["code"], "payload");
                    assert_eq!(form["redirect_uri"], REDIRECT);
                    assert!(form.contains_key("code_verifier"));
                    reply(&json!({
                        "token_type": "bearer", "id_token": ID, "access_token": "old-access",
                        "refresh_token": "old-refresh", "expires_in": 3600, "scope": "openid chatgpt.tokens.use.direct"
                    }))
                }
                "refresh_token" => {
                    assert_eq!(form["refresh_token"], "old-refresh");
                    assert!(!form.contains_key("scope"));
                    reply(&json!({
                        "token_type": "Bearer", "access_token": "new-access",
                        "refresh_token": "new-refresh", "expires_in": 3600
                    }))
                }
                _ => panic!("unexpected grant"),
            }
        }
        "/api/accounts/oauth/revoke" => {
            let form: Pairs = form_urlencoded::parse(&ask.body).into_owned().collect();
            assert_eq!(form["token"], "new-refresh");
            assert_eq!(form["token_type_hint"], "refresh_token");
            assert_eq!(form["client_id"], "issued");
            reply(&Value::Null)
        }
        _ => panic!("unexpected path"),
    })
    .await;
    let http = ToolSignIn::offline(CLIENT);
    let client = issuer(&stand, &http);
    let (pending, returned) = callback();
    let approved = client.finish(pending, returned, 1000).await.unwrap();
    assert_eq!(approved.registration.email, "ada@example.invalid");
    let saved = serde_json::to_vec(&approved).unwrap();
    let reopened = serde_json::from_slice(&saved).unwrap();
    let renewed = client.renew(&reopened, 2000).await.unwrap();
    assert!(renewed.registration.same_account(&approved.registration));
    assert_eq!(renewed.access.as_str(), "new-access");
    assert_eq!(renewed.expires_at_ms, 3_602_000);
    check_returning_login(&renewed);
    let debug = format!("{renewed:?}");
    assert!(!debug.contains("new-refresh") && !debug.contains("new-access") && !debug.contains(ID));
    client.revoke(&renewed).await.unwrap();
    assert_eq!(stand.asked(), ["POST", "GET", "POST", "POST"]);
    let (mut pending, returned) = callback();
    pending.returning = Some(Registration { subject: "other".into(), ..approved.registration });
    assert!(matches!(client.finish(pending, returned, 1000).await, Err(Error::DifferentAccount)));
}

fn check_returning_login(session: &Session) {
    let (_, page) = session.sign_in_again("urn:uuid:synthetic", RedirectUri::parse(REDIRECT).unwrap()).unwrap();
    let url = Url::parse(page.as_str()).unwrap();
    let params: Pairs = url.query_pairs().into_owned().collect();
    assert_eq!(params["id_token_hint"], ID);
    assert!(!params.contains_key("prompt"));
    assert!(!format!("{page:?}").contains(ID));
    let (_, signed_out) = attempt(Some(session.registration.clone()));
    assert!(!signed_out.contains_key("id_token_hint"));
    assert!(!signed_out.contains_key("prompt"));
}

#[tokio::test]
async fn identity_alone_can_ask_again_for_the_plan_but_cannot_use_it() {
    let stand = StandIn::answering(|ask| match ask.path.as_str() {
        "/.well-known/jwks.json" => reply(&keys()),
        "/api/accounts/oauth/token" => reply(&json!({
            "token_type": "Bearer", "id_token": ID, "scope": "openid chatgpt.tokens.use.directly",
            "access_token": "identity-only", "refresh_token": "cannot-use-plan", "expires_in": 3600
        })),
        _ => panic!("unexpected path"),
    })
    .await;
    let http = ToolSignIn::offline(CLIENT);
    let (pending, returned) = callback();
    let error = issuer(&stand, &http).finish(pending, returned, 1000).await.unwrap_err();
    let Error::NoPermission(saved) = error else { panic!("{error}") };
    let (retry, page) = saved.request_plan("urn:uuid:synthetic", RedirectUri::parse(REDIRECT).unwrap()).unwrap();
    let url = Url::parse(page.as_str()).unwrap();
    let params: Pairs = url.query_pairs().into_owned().collect();
    assert_eq!(params["client_id"], "issued");
    assert_eq!(params["login_hint"], "ada@example.invalid");
    assert_eq!(params["prompt"], "consent");
    assert_eq!(params["scope"], attempt(None).1["scope"]);
    assert_ne!(params["nonce"], "attempt");
    assert!(!params.contains_key("agent_name_hint"));
    assert_eq!(retry.returning, Some(saved));
    let (mut pending, returned) = callback();
    pending.nonce = SignInState::new("wrong");
    assert!(matches!(issuer(&stand, &http).finish(pending, returned, 1000).await, Err(Error::Identity)));
    assert_eq!(stand.asked(), ["POST", "GET", "POST", "GET"]);
}

#[tokio::test]
async fn a_renewal_that_drops_plan_permission_cannot_give_another_session() {
    let stand = StandIn::answering(|ask| {
        if ask.path == "/.well-known/jwks.json" {
            return reply(&keys());
        }
        let form: Pairs = form_urlencoded::parse(&ask.body).into_owned().collect();
        let scope = if form["grant_type"] == "authorization_code" { "chatgpt.tokens.use.direct" } else { "openid" };
        reply(&json!({
            "token_type": "Bearer", "id_token": ID, "scope": scope,
            "access_token": "access", "refresh_token": "renew", "expires_in": 3600
        }))
    })
    .await;
    let http = ToolSignIn::offline(CLIENT);
    let client = issuer(&stand, &http);
    let (pending, returned) = callback();
    let session = client.finish(pending, returned, 1000).await.unwrap();
    let error = client.renew(&session, 2000).await.unwrap_err();
    assert!(matches!(error, Error::NoPermission(saved) if saved == session.registration));
}

#[tokio::test]
async fn only_a_terminal_refusal_ends_the_session_and_no_redirect_gets_the_token() {
    let live = StandIn::answering(|ask| {
        if ask.path == "/.well-known/jwks.json" {
            return reply(&keys());
        }
        reply(&json!({
            "token_type":"Bearer", "id_token": ID, "access_token":"access", "refresh_token":"renew",
            "expires_in":3600, "scope":"chatgpt.tokens.use.direct"
        }))
    })
    .await;
    let http = ToolSignIn::offline(CLIENT);
    let (pending, returned) = callback();
    let session = issuer(&live, &http).finish(pending, returned, 1000).await.unwrap();
    for (code, name, expired) in [
        (400, "invalid_grant", true),
        (401, "refresh_token_reused", true),
        (401, "invalid_client", false),
        (503, "invalid_grant", false),
        (429, "invalid_grant", false),
        (307, "invalid_grant", false),
    ] {
        let stand = StandIn::answering(move |_| {
            Response::builder()
                .status(code)
                .header("Location", "/another")
                .body(Full::new(Bytes::from(json!({"error":name, "error_description":"private"}).to_string())))
                .unwrap()
        })
        .await;
        let failure = issuer(&stand, &http).renew(&session, 1000).await.unwrap_err();
        assert_eq!(matches!(failure, Error::Expired), expired);
        assert!(!format!("{failure:?}").contains("private"));
        assert_eq!(stand.asked(), ["POST"]);
    }
}

// Signed once with a throwaway RSA key. The test needs only the signature and public modulus.
const ID: &str = "eyJraWQiOiJzYW1wbGUiLCJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsImF1ZCI\
    6Imlzc3VlZCIsInN1YiI6InBlcnNvbiIsImVtYWlsIjoiYWRhQGV4YW1wbGUuaW52YWxpZCIsIm5vbmNlIjoiYXR0ZW1\
    wdCIsImV4cCI6MTAwfQ.o2qIv50o78o3NQLD9ns8EMo3HeZTKCu4UiSH30pJ_-B8UTOZu6N4Ery_Ds_tVYiYvFvxFxDL\
    ADP4uOrlNDnFvUkkWaJuRpnBH1grcGlHrttBTaRlKy-rFHgK2denG9rMg1RCN9LZXFSXsMi5xrL5n-SUR9wLCV-ZAtcJ\
    DCCJwh5JjEam686a7HOEJOTd4iE2O3ezzYRlWt3kyxB3Hb7p7D9Qk74mfggEyLFSshXlv8YwxZhAWIE_yOs86r4pxIrm\
    n7q7Ya1BCeZhA8lRGfpqOM7ncG3d9Rb6cAhw-V7AxS9CZDgm37DsXX_wyeGzXM00QWw_32r5M--0PB58sNxjRw";
const N: &str = "1miKQptFZSzBWlSSFtt_tIiLdf7U4caX3__lbW61vGZQ0KOSZqQ42Nz5Xjx14D-9ad4ITEi-3kVhTBqRg_4T8Q8pmi3x\
    PmYG_16aSyAEn24JTu5_iCY9rbO_tfAks9SPML_EKbgCk1EKe_o5JsVFeD-7HZ1fCP80BHheenkFlX9PBt5peOLVht5_\
    rhsqH_PE114ycE9QLL3mOdbqXlHZGSGUvnz4EAlG4ZOTYBP1BfcG2BDeZ8zQtSzAKjkyuRJ-DggS3U2XLP_SLX9QO0pH\
    BkEqElDXKOR6tQSk-Ia5FmAjJIBJU_a_TFU213wLOxJxI7fX6vNDBVewhD95Ts8KsQ";
fn keys() -> Value {
    json!({"keys":[{"kid":"sample","alg":"RS256","use":"sig","kty":"RSA","e":"AQAB","n":N}]})
}

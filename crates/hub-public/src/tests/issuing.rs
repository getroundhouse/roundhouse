use std::path::Path;
use std::time::SystemTime;

use data_encoding::BASE64URL_NOPAD;
use protocol::model::{ProjectId, WorkspaceId};
use public_address::HubName;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use rustls::version::TLS12;
use serde_json::{Value, json};

use super::carried::{certificate_for, open_showing};
use super::gateway::{Gateway, get};
use crate::entrance::Limits;
use crate::kept::KeptFile;
use crate::{ForAws, Issuer, NotIssued};

const ROLE: &str = "arn:aws:iam::123456789012:role/agents";

/// Gives the hub a name, as turning its public address on does.
fn named(dir: &Path) -> HubName {
    let file = KeptFile::in_dir(dir);
    let kept = file.read_or_new().unwrap();
    file.write(&kept).unwrap();
    kept.name_key().unwrap().public().hub()
}

fn issuer(dir: &Path) -> Issuer {
    Issuer::on_domain(dir, "hubs.example".to_owned())
}

fn token(issuer: &Issuer) -> Result<String, NotIssued> {
    let (project, workspace) = (ProjectId::from("p1"), WorkspaceId::from("w1"));
    let token = issuer.token_for_aws(&ForAws { project: &project, workspace: Some(&workspace), role: ROLE })?;
    Ok(token.as_str().to_owned())
}

fn part(token: &str, at: usize) -> Value {
    let part = token.split('.').nth(at).unwrap();
    serde_json::from_slice(&BASE64URL_NOPAD.decode(part.as_bytes()).unwrap()).unwrap()
}

/// Whether one of `keys` signed the token, by the ID and the numbers it gives, as a service checks. Each key has to say
/// it's of the one kind the hub has.
fn is_signed_by(token: &str, keys: &Value) -> bool {
    let number = |key: &Value, name: &str| BASE64URL_NOPAD.decode(key[name].as_str().unwrap().as_bytes()).unwrap();
    let (text, signature) = token.rsplit_once('.').unwrap();
    let signature = BASE64URL_NOPAD.decode(signature.as_bytes()).unwrap();
    let header = part(token, 0);
    assert_eq!(header["alg"], "RS256");
    keys["keys"].as_array().unwrap().iter().filter(|key| key["kid"] == header["kid"]).any(|key| {
        assert_eq!([&key["kty"], &key["alg"], &key["use"]], ["RSA", "RS256", "sig"]);
        let (n, e) = (number(key, "n"), number(key, "e"));
        assert_eq!(n.len(), 3072 / 8);
        let key = RsaPublicKeyComponents { n, e };
        key.verify(&RSA_PKCS1_2048_8192_SHA256, text.as_bytes(), &signature).is_ok()
    })
}

#[tokio::test]
async fn aws_can_check_a_token_with_only_what_the_hubs_public_address_shows() {
    let gateway = Gateway::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (hub, issuer) = (named(dir.path()), issuer(dir.path()));
    let (certified, root) = certificate_for(&[hub]);
    let (entrance, id) = open_showing(&gateway, hub, certified, issuer.files(hub).unwrap(), Limits::DEFAULT).await;
    let read = async |url: &str| {
        let connection = gateway.reach(id).await;
        let asked = get(&connection, url.strip_prefix("https://").unwrap(), &root, &TLS12);
        let (_, answer) = waiting::task::for_signal("the hub's answer", asked).await.unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1.1 200 "), "{url}: {head}");
        assert!(head.contains("content-type: application/json"), "{url}: {head}");
        serde_json::from_str::<Value>(body).unwrap()
    };
    let url = format!("https://oidc.{hub}.hubs.example");

    let discovery = read(&format!("{url}/.well-known/openid-configuration")).await;
    let keys = read(discovery["jwks_uri"].as_str().unwrap()).await;
    let before = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let token = token(&issuer).unwrap();

    assert_eq!(
        discovery,
        json!({
            "issuer": url,
            "jwks_uri": format!("{url}/.well-known/jwks.json"),
            "response_types_supported": ["id_token"],
            "subject_types_supported": ["public"],
            "id_token_signing_alg_values_supported": ["RS256"],
            "claims_supported": ["aud", "exp", "iat", "iss", "sub", "workspace_id"],
        })
    );
    assert!(is_signed_by(&token, &keys));
    let mut claims = part(&token, 1);
    let [from, until] = ["iat", "exp"].map(|at| claims.as_object_mut().unwrap().remove(at).unwrap());
    assert!((before..before + 60).contains(&from.as_u64().unwrap()));
    assert_eq!(until.as_u64().unwrap() - from.as_u64().unwrap(), 5 * 60);
    assert_eq!(
        claims,
        json!({
            "iss": url,
            "sub": "project:p1",
            "aud": "sts.amazonaws.com",
            "workspace_id": "w1",
            "https://aws.amazon.com/roles": [ROLE],
            "https://aws.amazon.com/role_session_name": "roundhouse-w1",
            "https://aws.amazon.com/session_duration": 3600,
            "https://aws.amazon.com/tags": {
                "principal_tags": { "RoundhouseProject": ["p1"], "RoundhouseWorkspace": ["w1"] },
            },
        })
    );
    entrance.close().await;
}

#[test]
fn a_hub_keeps_its_signing_key_and_doesnt_replace_one_it_cant_read() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(token(&issuer(dir.path())), Err(NotIssued::NoAddress)));
    named(dir.path());
    let key_of = |token: &str| part(token, 0)["kid"].clone();

    let first = key_of(&token(&issuer(dir.path())).unwrap());

    assert_eq!(key_of(&token(&issuer(dir.path())).unwrap()), first, "the key changed as the hub started again");
    let file = dir.path().join("oidc-signing-key.json");
    std::fs::remove_file(&file).unwrap();
    assert_ne!(key_of(&token(&issuer(dir.path())).unwrap()), first, "AWS would check with the key it remembers");
    std::fs::write(&file, "{}").unwrap();
    assert!(matches!(token(&issuer(dir.path())), Err(NotIssued::Key(_))));
    assert_eq!(std::fs::read(&file).unwrap(), b"{}");
}

/// As when a hub that's stopping is still making its key while the next one starts.
#[test]
fn hubs_that_make_a_key_at_once_agree_on_one() {
    let dir = tempfile::tempdir().unwrap();
    named(dir.path());

    let keys = std::thread::scope(|scope| {
        let made = [(), ()].map(|()| scope.spawn(|| part(&token(&issuer(dir.path())).unwrap(), 0)["kid"].clone()));
        made.map(|made| made.join().unwrap())
    });

    assert_eq!(keys[0], keys[1]);
    assert_eq!(part(&token(&issuer(dir.path())).unwrap(), 0)["kid"], keys[0]);
}

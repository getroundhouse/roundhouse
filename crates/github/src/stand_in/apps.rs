use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use parking_lot::Mutex;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use serde::de::DeserializeOwned;

use super::super::apps::{Claims, GithubAppKey};
use super::script::Answering;
use super::{Answer, MADE_UP_APP_KEY};

/// None to start with, and what [`Installed::set`] gives from then on.
#[derive(Clone)]
pub struct Installed(Arc<Mutex<Answer>>);

impl Default for Installed {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Answer::installations(&[]))))
    }
}

impl Installed {
    /// `installations` is made with [`Answer::installations`].
    pub fn set(&self, installations: Answer) {
        *self.0.lock() = installations;
    }
}

/// The most GitHub takes between when a JWT says it was made and when it ends.
const LONGEST_JWT_S: i64 = 10 * 60;

/// A JWT that isn't [`signed_by_the_key`] is a 401, as GitHub refuses one. `None` for any call not about an app.
pub(super) fn as_the_app(answering: &mut Answering, head: &str) -> Option<Answer> {
    let line = head.lines().next().unwrap_or_default();
    if let Some(code) = line.strip_prefix("POST /app-manifests/").and_then(|rest| rest.split_once("/conversions ")) {
        return Some(answering.conversions.remove(code.0).unwrap_or_else(|| Answer::status(404, Vec::new())));
    }
    if !line.contains(" /app/") && !line.starts_with("GET /app ") {
        return None;
    }
    if !signed_by_the_key(head) {
        return Some(Answer::status(401, Vec::new()));
    }
    if line.starts_with("GET /app ") {
        return Some(Answering::next(&mut answering.apps).unwrap_or_else(|| Answer::status(404, Vec::new())));
    }
    if line.starts_with("GET /app/installations?") || line.starts_with("GET /app/installations ") {
        if let Some(installed) = &answering.installed {
            return Some(installed.0.lock().clone());
        }
        return Some(Answering::next(&mut answering.installations).unwrap_or_else(|| Answer::installations(&[])));
    }
    let installation =
        line.strip_prefix("POST /app/installations/").and_then(|rest| rest.split_once("/access_tokens "));
    let minted = installation.and_then(|(id, _)| answering.minted.get_mut(&id.parse().ok()?));
    Some(minted.and_then(Answering::next).unwrap_or_else(|| Answer::status(404, Vec::new())))
}

pub(super) fn named(answering: &Answering, head: &str) -> Option<Answer> {
    let (name, _) = head.strip_prefix("GET /users/")?.split_once(' ')?;
    let name = name.replace("%5B", "[").replace("%5D", "]");
    Some(answering.named.get(&name).cloned().unwrap_or_else(|| Answer::status(404, Vec::new())))
}

pub(super) fn numbered(answering: &mut Answering, head: &str) -> Option<Answer> {
    let (number, _) = head.strip_prefix("GET /user/")?.split_once(' ')?;
    if head.lines().any(|line| line.to_ascii_lowercase().starts_with("authorization:")) {
        return Some(Answer::status(401, Vec::new()));
    }
    let answers = answering.numbered.get_mut(&number.parse().ok()?);
    Some(answers.and_then(Answering::next).unwrap_or_else(|| Answer::status(404, Vec::new())))
}

fn signed_by_the_key(head: &str) -> bool {
    let Some(jwt) = head.lines().find_map(|line| line.strip_prefix("authorization: Bearer ")) else { return false };
    let [header, claims, signature] = jwt.split('.').collect::<Vec<_>>()[..] else { return false };
    let key = GithubAppKey::new(MADE_UP_APP_KEY).key_pair().unwrap();
    let public = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public().as_ref());
    let Ok(signature) = URL_SAFE_NO_PAD.decode(signature) else { return false };
    if public.verify(format!("{header}.{claims}").as_bytes(), &signature).is_err() {
        return false;
    }
    let (Some(header), Some(claims)) = (read::<serde_json::Value>(header), read::<Claims>(claims)) else {
        return false;
    };
    let now = Timestamp::now().as_second();
    header["alg"] == "RS256"
        && claims.iat <= now
        && now < claims.exp
        && claims.exp - claims.iat <= LONGEST_JWT_S
        && claims.iss.parse::<u64>().is_ok()
}

fn read<T: DeserializeOwned>(part: &str) -> Option<T> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
}

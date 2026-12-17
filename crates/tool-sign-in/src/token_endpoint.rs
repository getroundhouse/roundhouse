use std::time::Duration;

use protocol::model::ToolScopes;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::fetch::{Answer, json};
use crate::offline_access::without_offline;
use crate::{AccessToken, Failure, OauthError, RefreshToken};

#[derive(Debug)]
pub struct Granted {
    pub access: AccessToken,
    /// From when it was given. `None` where the authorization server doesn't say.
    pub lasts: Option<Duration>,
    /// `None` where it can't be renewed.
    pub refresh: Option<RefreshToken>,
    /// Without the scope that asks for a refresh token. `None` where the authorization server doesn't say, which means
    /// what was asked for or, of a renewal, what was granted before, by RFC 6749, sections 5.1 and 6.
    pub scopes: Option<ToolScopes>,
}

#[derive(Deserialize)]
struct Given {
    access_token: AccessToken,
    token_type: String,
    #[serde(default)]
    expires_in: Option<Value>,
    #[serde(default)]
    refresh_token: Option<RefreshToken>,
    #[serde(default)]
    scope: Option<Value>,
}

#[derive(Deserialize)]
pub(crate) struct Refusal {
    #[serde(deserialize_with = "named")]
    pub(crate) error: OauthError,
}

/// Slack can report an OAuth error in a successful HTTP response. An unrelated extension on a
/// successful grant must not discard tokens, especially a rotated refresh token.
pub(crate) fn refused(answer: &Answer) -> Option<Refusal> {
    #[derive(Deserialize)]
    struct Status {
        ok: bool,
    }
    if answer.refused() || (answer.succeeded() && json::<Status>(answer).is_some_and(|s| !s.ok)) {
        return json(answer);
    }
    None
}

fn named<'de, D: Deserializer<'de>>(deserializer: D) -> Result<OauthError, D::Error> {
    Ok(OauthError::new(&String::deserialize(deserializer)?))
}

pub(crate) fn granted(answer: Answer) -> Result<Granted, Failure> {
    if !answer.succeeded() {
        return Err(answer.failure());
    }
    let what = "no token that goes in an Authorization header";
    let given = json::<Given>(&answer).filter(|given| !given.access_token.as_str().is_empty());
    let given = given.filter(|given| given.token_type.eq_ignore_ascii_case("bearer"));
    let Some(Given { access_token, expires_in, refresh_token, scope, .. }) = given else {
        return Err(Failure::Unreadable { host: answer.host, what });
    };
    let refresh = refresh_token.filter(|refresh| !refresh.as_str().is_empty());
    let lasts = expires_in.as_ref().and_then(seconds);
    Ok(Granted { access: access_token, lasts, refresh, scopes: scope.as_ref().and_then(scopes) })
}

/// `None` where `said` can't be read, as with [`seconds`], or allows nothing but a refresh token.
fn scopes(said: &Value) -> Option<ToolScopes> {
    let scopes = without_offline(ToolScopes::said(said.as_str()?)?);
    (!scopes.is_empty()).then_some(scopes)
}

/// Some write it as text or with a fraction. What can't be read gives `None`, rather than throw away the tokens beside
/// it, which may be good once.
fn seconds(said: &Value) -> Option<Duration> {
    let seconds = said.as_f64().or_else(|| said.as_str()?.trim().parse().ok())?;
    Duration::try_from_secs_f64(seconds).ok()
}

use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::GithubToken;
use serde::{Deserialize, Serialize};

use super::super::Github;
use super::super::client::unavailable;
use super::code::DeviceCode;
use super::pacing::{Asked, paced};
use super::refusal::DeviceFlowError;

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

protocol::tokens!(
    /// Kept in the sign-in's login file, and sent nowhere but GitHub.
    GithubRefreshToken,
);

#[derive(Debug)]
pub enum Approval {
    Granted(Granted),
    Refused,
    Ended,
    Failed(String),
}

#[derive(Debug)]
pub struct Granted {
    pub token: GithubToken,
    /// `None` for a token that doesn't end.
    pub lasts: Option<Duration>,
    /// Given only with a token that ends, with how long it lasts.
    pub refresh: Option<(GithubRefreshToken, Option<Duration>)>,
}

#[derive(Serialize)]
struct Asking<'a> {
    client_id: &'a str,
    device_code: &'a str,
    grant_type: &'a str,
}

#[derive(Deserialize)]
pub(super) struct Given {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    refresh_token_expires_in: Option<u64>,
}

impl Github {
    /// Asks no more often than `least` allows, as [`paced`] says. Dropping the future stops asking.
    pub async fn wait_for_approval(&self, code: &DeviceCode, least: Duration) -> Approval {
        paced(code.interval, least, code.ends, || self.ask_after_token(code)).await
    }

    /// Asks GitHub once for the sign-in's token, with no time limit but the caller's.
    pub(super) async fn ask_after_token(&self, code: &DeviceCode) -> Result<Asked, ApiError> {
        let asking = Asking {
            client_id: self.config.client_id.as_str(),
            device_code: code.device.as_str(),
            grant_type: DEVICE_GRANT,
        };
        let (status, body) = self.post_to_login("/login/oauth/access_token", &asking).await?;
        if !(200..300).contains(&status) {
            return Err(unavailable(format!("GitHub answered {status} when asked after a sign-in's token")));
        }
        if let Ok(given) = serde_json::from_str::<Given>(&body) {
            return Ok(Asked::Done(Approval::Granted(granted(given))));
        }
        let Ok(said) = serde_json::from_str::<DeviceFlowError>(&body) else {
            return Err(unavailable("GitHub answered with neither a token nor an error when asked after a sign-in's"));
        };
        Ok(match said.error.as_str() {
            "authorization_pending" => Asked::Again,
            "slow_down" => Asked::SlowDown { interval: said.interval.map(Duration::from_secs) },
            "expired_token" => Asked::Done(Approval::Ended),
            "access_denied" => Asked::Done(Approval::Refused),
            // Such as `device_flow_disabled`, `incorrect_client_credentials` or `incorrect_device_code`, none of which
            // asking again changes.
            _ => Asked::Done(Approval::Failed(said.said())),
        })
    }
}

pub(super) fn granted(given: Given) -> Granted {
    let Given { access_token, expires_in, refresh_token, refresh_token_expires_in } = given;
    let refresh = refresh_token
        .map(|refresh| (GithubRefreshToken::new(refresh), refresh_token_expires_in.map(Duration::from_secs)));
    Granted { token: GithubToken::new(access_token), lasts: expires_in.map(Duration::from_secs), refresh }
}

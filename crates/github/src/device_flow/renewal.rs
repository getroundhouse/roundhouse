use protocol::client::ApiError;
use serde::Serialize;

use super::super::Github;
use super::super::client::{unavailable, within};
use super::approval::{GithubRefreshToken, Given, Granted, granted};
use super::refusal::DeviceFlowError;

const REFRESH_GRANT: &str = "refresh_token";

const BAD_REFRESH_TOKEN: &str = "bad_refresh_token";

#[derive(Debug)]
pub enum Renewal {
    Renewed(Granted),
    /// Only signing in again gets past it.
    Refused(String),
}

/// No client secret, since the client ID is all GitHub needs to renew.
#[derive(Serialize)]
struct Renewing<'a> {
    client_id: &'a str,
    grant_type: &'a str,
    refresh_token: &'a str,
}

impl Github {
    /// GitHub revokes the token and `refresh` as it answers, so keep what it gives before anything relies on it.
    /// `Unavailable` for anything but a token or `bad_refresh_token`, which may pass by the next try. *Unconfirmed:*
    /// trying again after every answer but those two.
    pub async fn renew(&self, refresh: &GithubRefreshToken) -> Result<Renewal, ApiError> {
        let asking = Renewing {
            client_id: self.config.client_id.as_str(),
            grant_type: REFRESH_GRANT,
            refresh_token: refresh.as_str(),
        };
        let (status, body) = within(self.post_to_login("/login/oauth/access_token", &asking)).await?;
        if !(200..300).contains(&status) {
            return Err(unavailable(format!("GitHub answered {status} when asked to renew a sign-in's token")));
        }
        if let Ok(given) = serde_json::from_str::<Given>(&body) {
            return Ok(Renewal::Renewed(granted(given)));
        }
        match serde_json::from_str::<DeviceFlowError>(&body) {
            Ok(said) if said.error == BAD_REFRESH_TOKEN => Ok(Renewal::Refused(said.said())),
            // Such as `incorrect_client_credentials`, which says nothing of what renews the token, so it's tried again
            // with the same.
            Ok(said) => Err(unavailable(format!("asked to renew a sign-in's token, {}", said.said()))),
            Err(_) => Err(unavailable("GitHub answered with neither a token nor an error when asked to renew one")),
        }
    }
}

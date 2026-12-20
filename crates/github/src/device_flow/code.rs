use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::GithubUserCode;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::super::Github;
use super::super::client::{unavailable, within};
use super::refusal;

/// What an agent could need on GitHub, as with the person's own login. Without `workflow`, GitHub refuses a push that
/// changes `.github/workflows/`. `delete_repo` and the `admin:` scopes are left out, as `gh` asks for them only when
/// told to.
pub(crate) const SCOPES: &str = "repo workflow read:org gist project write:packages user:email";

/// GitHub's documented default, for when it gives none.
pub(super) const DEFAULT_INTERVAL: Duration = Duration::from_secs(5);

protocol::tokens!(
    /// With the client ID it's all it takes to get the token, so the hub keeps it only in memory, while the sign-in
    /// waits.
    GithubDeviceCode,
);

#[derive(Debug)]
pub struct DeviceCode {
    pub device: GithubDeviceCode,
    pub user_code: GithubUserCode,
    /// Where the person types `user_code`, such as `https://github.com/login/device`.
    pub address: String,
    pub lasts: Duration,
    pub(super) ends: Instant,
    pub(super) interval: Duration,
}

#[derive(Serialize)]
struct Asking<'a> {
    client_id: &'a str,
    scope: &'a str,
}

#[derive(Deserialize)]
struct Given {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    #[serde(default)]
    interval: Option<u64>,
}

impl Github {
    /// Refused with `Unavailable` for anything but a code.
    pub async fn device_code(&self) -> Result<DeviceCode, ApiError> {
        let asking = Asking { client_id: self.config.client_id.as_str(), scope: SCOPES };
        let (status, body) = within(self.post_to_login("/login/device/code", &asking)).await?;
        let given = Instant::now();
        if !(200..300).contains(&status) {
            return Err(unavailable(format!("GitHub answered {status} when asked for a sign-in's code")));
        }
        let code: Given = serde_json::from_str(&body).map_err(|_| refusal("for a sign-in's code", &body))?;
        let lasts = Duration::from_secs(code.expires_in);
        let interval = code.interval.map_or(DEFAULT_INTERVAL, Duration::from_secs);
        Ok(DeviceCode {
            device: GithubDeviceCode::new(code.device_code),
            user_code: code.user_code.into(),
            address: code.verification_uri,
            lasts,
            ends: given + lasts,
            interval,
        })
    }
}

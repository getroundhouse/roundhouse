use std::time::Duration;

use jiff::Timestamp;
use protocol::client::ApiError;
use protocol::model::{GithubAppId, GithubAppSaid, GithubInstallationId, GithubToken, GithubUser};
use serde::Deserialize;
use tracing::warn;

use super::super::Github;
use super::super::client::{Answered, limited_now, unavailable, within};
use super::GithubAppKey;
use super::made::Account;

/// As GitHub's docs say every one lasts, for when its end can't be read.
const INSTALLATION_TOKEN_LASTS: Duration = Duration::from_hours(1);

/// The most GitHub gives.
const PER_PAGE: usize = 100;

/// Far more than one person installs an app on, so the hub stops at a GitHub that never stops listing.
const PAGES: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    pub id: GithubInstallationId,
    /// The user or organization it's on.
    pub on: GithubUser,
}

#[derive(Debug)]
pub enum Minted {
    Token { token: GithubToken, ends_at_ms: i64 },
    Gone,
}

/// One on an enterprise names no user or organization, and isn't one an agent pushes through.
#[derive(Deserialize)]
struct Listed {
    id: u64,
    #[serde(default)]
    account: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Given {
    token: String,
    #[serde(default)]
    expires_at: Option<String>,
}

#[derive(Deserialize)]
struct Said {
    slug: String,
    name: String,
    owner: Account,
}

impl Github {
    /// Refused as [`Github::installations`] is.
    pub async fn app(&self, app: GithubAppId, key: &GithubAppKey) -> Result<GithubAppSaid, ApiError> {
        let jwt = key.signed_as(app, Timestamp::now().as_millisecond())?;
        let answered = within(self.ask(http::Method::GET, "/app", Some(jwt.as_str()), None)).await?;
        let said: Said = serde_json::from_str(&as_app(&answered, "what it is")?.body)
            .map_err(|e| unavailable(format!("what GitHub answered the app of itself isn't an app: {e}")))?;
        Ok(GithubAppSaid { slug: said.slug.into(), name: said.name, owner: said.owner.user() })
    }

    /// Refused with `Conflict` for a key the hub can't sign with, and otherwise with `Unavailable`, including for more
    /// than [`PAGES`] pages, so a list it returns is every installation there is.
    pub async fn installations(&self, app: GithubAppId, key: &GithubAppKey) -> Result<Vec<Installation>, ApiError> {
        let mut installations = Vec::new();
        for page in 1..=PAGES {
            let jwt = key.signed_as(app, Timestamp::now().as_millisecond())?;
            let path = format!("/app/installations?per_page={PER_PAGE}&page={page}");
            let answered = within(self.ask(http::Method::GET, &path, Some(jwt.as_str()), None)).await?;
            let listed: Vec<Listed> = serde_json::from_str(&as_app(&answered, "for its installations")?.body)
                .map_err(|e| unavailable(format!("what GitHub listed of the app's installations isn't a list: {e}")))?;
            let last = listed.len() < PER_PAGE;
            installations.extend(listed.into_iter().filter_map(|listed| {
                let on = serde_json::from_value::<Account>(listed.account?).ok()?;
                Some(Installation { id: GithubInstallationId::new(listed.id), on: on.user() })
            }));
            if last {
                return Ok(installations);
            }
        }
        Err(unavailable(format!("GitHub listed more than {PAGES} pages of the app's installations")))
    }

    /// One minted takes nothing from the last, which works on until it ends. Refused as [`Github::installations`] is.
    pub async fn installation_token(
        &self,
        app: GithubAppId,
        key: &GithubAppKey,
        installation: GithubInstallationId,
    ) -> Result<Minted, ApiError> {
        let jwt = key.signed_as(app, Timestamp::now().as_millisecond())?;
        let path = format!("/app/installations/{installation}/access_tokens");
        let answered = within(self.ask(http::Method::POST, &path, Some(jwt.as_str()), None)).await?;
        let given_at = Timestamp::now();
        if answered.status == 404 {
            return Ok(Minted::Gone);
        }
        let given: Given = serde_json::from_str(&as_app(&answered, "for an installation's token")?.body)
            .map_err(|_| unavailable("what GitHub answered when asked for an installation's token isn't one"))?;
        let ends = given.expires_at.as_deref().and_then(|said| said.parse::<Timestamp>().ok());
        let ends_at_ms = ends.map_or_else(
            || {
                warn!(
                    name: "github.installation_token_end_unread",
                    said = given.expires_at,
                    "Couldn't read when GitHub says an installation's token ends"
                );
                given_at.checked_add(INSTALLATION_TOKEN_LASTS).map_or(i64::MAX, Timestamp::as_millisecond)
            },
            Timestamp::as_millisecond,
        );
        Ok(Minted::Token { token: GithubToken::new(given.token), ends_at_ms })
    }
}

fn as_app<'a>(answered: &'a Answered, what: &str) -> Result<&'a Answered, ApiError> {
    if answered.limited {
        return Err(limited_now());
    }
    match answered.status {
        _ if answered.succeeded() => Ok(answered),
        401 => Err(unavailable(format!(
            "GitHub refused the app's key when asked {what}, as when the app has been deleted or its key revoked"
        ))),
        status => Err(unavailable(format!("GitHub answered {status} when asked {what}"))),
    }
}

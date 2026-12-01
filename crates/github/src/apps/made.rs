use protocol::client::github_apps::GithubManifestCode;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAppId, GithubAppSlug, GithubUser, GithubUserId};
use serde::Deserialize;

use super::super::Github;
use super::super::client::{Answered, limited_now, unavailable, within};
use super::GithubAppKey;

#[derive(Debug)]
pub struct MadeApp {
    pub id: GithubAppId,
    pub slug: GithubAppSlug,
    pub name: String,
    pub owner: GithubUser,
    pub key: GithubAppKey,
}

/// The client and webhook secrets GitHub also gives go unread, since nothing signs in as the app or sends it hooks.
/// *Unconfirmed.*
#[derive(Deserialize)]
struct Made {
    id: u64,
    slug: String,
    name: String,
    owner: Account,
    pem: String,
}

#[derive(Deserialize)]
pub(super) struct Account {
    pub(super) id: u64,
    pub(super) login: String,
}

impl Account {
    pub(super) fn user(self) -> GithubUser {
        GithubUser { id: GithubUserId::new(self.id), name: self.login.into() }
    }
}

impl Github {
    /// GitHub takes each code once, within an hour, asked with no login. Refused with `InvalidRequest` for a code
    /// GitHub doesn't know, and otherwise with `Unavailable`, whose message never holds the answer, since it holds the
    /// key.
    pub async fn make_app(&self, code: &GithubManifestCode) -> Result<MadeApp, ApiError> {
        let path = format!("/app-manifests/{}/conversions", path_part(code.as_str()));
        let answered = within(self.ask(http::Method::POST, &path, None, None)).await?;
        let Answered { status, limited, body, .. } = &answered;
        if *limited {
            return Err(limited_now());
        }
        if matches!(status, 404 | 422) {
            let message = "GitHub doesn't know that code, as once it has been used or has ended";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        if !answered.succeeded() {
            return Err(unavailable(format!("GitHub answered {status} when asked to make the app")));
        }
        let made: Made = serde_json::from_str(body)
            .map_err(|_| unavailable("what GitHub answered when asked to make the app isn't an app"))?;
        Ok(MadeApp {
            id: GithubAppId::new(made.id),
            slug: made.slug.into(),
            name: made.name,
            owner: made.owner.user(),
            key: GithubAppKey::new(made.pem),
        })
    }

    /// The bot user of the app `slug`, asked for its number, which makes the address GitHub links its commits to.
    pub async fn bot(&self, slug: &GithubAppSlug) -> Result<GithubUser, ApiError> {
        let path = format!("/users/{}%5Bbot%5D", path_part(slug.as_str()));
        let answered = within(self.ask(http::Method::GET, &path, None, None)).await?;
        if answered.limited {
            return Err(limited_now());
        }
        if !answered.succeeded() {
            return Err(unavailable(format!("GitHub answered {} when asked for the app's bot", answered.status)));
        }
        let bot: Account = serde_json::from_str(&answered.body)
            .map_err(|e| unavailable(format!("what GitHub answered for the app's bot isn't a user: {e}")))?;
        Ok(bot.user())
    }
}

/// Escapes all but what GitHub's codes and slugs are made of, so none can reach another of GitHub's addresses.
pub(super) fn path_part(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

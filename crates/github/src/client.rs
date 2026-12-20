use std::time::Duration;

use octocrab::Octocrab;
use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::{GithubToken, GithubUser, GithubUserId};
use serde::{Deserialize, Serialize};
use tokio::sync::OnceCell;
use tracing::warn;

use super::GithubConfig;
use super::expiration::ends_at_ms;
use crate::GithubProfile;

/// Long enough for a slow network and a TLS handshake, and short enough not to keep a client waiting on a GitHub it
/// can't reach.
pub const ASK_WITHIN: Duration = Duration::from_secs(15);

const EXPIRATION: &str = "github-authentication-token-expiration";

pub struct Github {
    pub(super) config: GithubConfig,
    /// Made on the first call, on the runtime that runs it, since Octocrab starts a task as it's made. Making it also
    /// loads the system's certificates, so a machine without them fails only its calls.
    client: OnceCell<Octocrab>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenOwner {
    pub user: GithubUser,
    pub profile: GithubProfile,
    /// `None` when GitHub gives no end, or one that can't be read.
    pub ends_at_ms: Option<i64>,
}

/// GitHub gives `email` only as the one the profile shows everyone, whatever the token may read.
#[derive(Deserialize)]
struct User {
    id: u64,
    login: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

pub(super) struct Answered {
    pub(super) status: u16,
    pub(super) limited: bool,
    expiration: Option<String>,
    pub(super) body: String,
}

impl Answered {
    pub(super) fn succeeded(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

impl Github {
    pub fn new(config: GithubConfig) -> Self {
        Self { config, client: OnceCell::new() }
    }

    pub fn app_page(&self) -> String {
        self.config.app_page()
    }

    /// A blank name or email is none. Refused with `InvalidRequest` when GitHub doesn't take the token as a user's, as
    /// once it's ended or been revoked, and otherwise with `Unavailable`.
    pub async fn token_owner(&self, token: &GithubToken) -> Result<TokenOwner, ApiError> {
        owner(within(self.ask(http::Method::GET, "/user", Some(token.as_str()), None)).await?)
    }

    /// Asked as nobody, for an account whose own token can't be used. With no login, GitHub takes 60 such calls an hour
    /// from one address, counting other programs there, so a caller asks sparingly and stops for a while once it's
    /// [`NotRead::Limited`].
    pub async fn user_numbered(&self, id: GithubUserId) -> Result<TokenOwner, NotRead> {
        let path = format!("/user/{}", id.get());
        let answered = within(self.ask(http::Method::GET, &path, None, None)).await.map_err(NotRead::Failed)?;
        if answered.limited {
            return Err(NotRead::Limited);
        }
        if answered.status == 404 {
            return Err(NotRead::NoSuchUser);
        }
        owner(answered).map_err(NotRead::Failed)
    }

    /// Unbounded, so its caller puts its own limit on the whole call.
    pub(super) async fn ask(
        &self,
        method: http::Method,
        path: &str,
        bearer: Option<&str>,
        body: Option<&serde_json::Value>,
    ) -> Result<Answered, ApiError> {
        let anyone = self.client().await?;
        let bearing;
        let client = match bearer {
            Some(bearer) => {
                bearing = anyone.user_access_token(bearer.to_string()).map_err(|e| not_reached(&e))?;
                &bearing
            }
            None => anyone,
        };
        let request = client.build_request(http::Request::builder().method(method).uri(path), body);
        let response = client.execute(request.map_err(|e| not_reached(&e))?).await.map_err(|e| not_reached(&e))?;
        let status = response.status().as_u16();
        let header =
            |name: &str| response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        let calls_left = header("x-ratelimit-remaining");
        let limited =
            status == 429 || (status == 403 && (header("retry-after").is_some() || calls_left.as_deref() == Some("0")));
        let expiration = header(EXPIRATION);
        let body = client.body_to_string(response).await.map_err(|e| not_reached(&e))?;
        Ok(Answered { status, limited, expiration, body })
    }

    /// Asks for JSON, since the device flow otherwise answers form-encoded. Unbounded, as `ask` is.
    pub(super) async fn post_to_login(&self, path: &str, body: &impl Serialize) -> Result<(u16, String), ApiError> {
        let client = self.client().await?;
        let uri = format!("{}{path}", self.config.login);
        let asking = http::Request::post(uri).header(http::header::ACCEPT, "application/json");
        let request = client.build_request(asking, Some(body)).map_err(|e| not_reached(&e))?;
        let response = client.execute(request).await.map_err(|e| not_reached(&e))?;
        let status = response.status().as_u16();
        let body = client.body_to_string(response).await.map_err(|e| not_reached(&e))?;
        Ok((status, body))
    }

    pub(super) async fn client(&self) -> Result<&Octocrab, ApiError> {
        self.client
            .get_or_try_init(|| async {
                #[cfg(any(test, feature = "testing"))]
                if let Some(client) = stand_in(&self.config.api) {
                    return Ok(client);
                }
                let builder = Octocrab::builder().base_uri(self.config.api.as_str()).map_err(|e| not_reached(&e))?;
                builder.build().map_err(|e| not_reached(&e))
            })
            .await
    }
}

/// Octocrab's default connector reads the system's certificates even for the stand-in's plain HTTP. A busy Mac
/// can fail that read before the stand-in gets a single request.
#[cfg(any(test, feature = "testing"))]
fn stand_in(api: &str) -> Option<Octocrab> {
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;
    use octocrab::service::middleware::base_uri::BaseUriLayer;
    use octocrab::{AuthState, OctocrabBuilder};

    let base = api.parse::<http::Uri>().ok()?;
    if base.scheme_str() != Some("http") || base.host() != Some("127.0.0.1") {
        return None;
    }
    let http = Client::builder(TokioExecutor::new()).build_http();
    let Ok(client) = OctocrabBuilder::new_empty()
        .with_service(http)
        .with_layer(&BaseUriLayer::new(base))
        .with_auth(AuthState::None)
        .build();
    Some(client)
}

fn owner(answer: Answered) -> Result<TokenOwner, ApiError> {
    let Answered { status, limited, expiration, body } = answer;
    if limited {
        return Err(limited_now());
    }
    if matches!(status, 401 | 403) {
        let message = "GitHub doesn't take that token as a user's, as when it has ended or been revoked";
        return Err(ApiError::new(ErrorCode::InvalidRequest, message));
    }
    if !(200..300).contains(&status) {
        return Err(unavailable(format!("GitHub answered {status}")));
    }
    let user: User = serde_json::from_str(&body)
        .map_err(|e| unavailable(format!("what GitHub answered isn't a user, as `GET /user` gives: {e}")))?;
    let ends_at_ms = expiration.and_then(|said| {
        let read = ends_at_ms(&said);
        if read.is_none() {
            warn!(
                name: "github.token_end_unread",
                said,
                "Couldn't read when GitHub says a token ends, so its record says it doesn't"
            );
        }
        read
    });
    let User { id, login, name, email } = user;
    let said = |text: Option<String>| text.map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    let profile = GithubProfile { name: said(name), email: said(email) };
    Ok(TokenOwner { user: GithubUser { id: GithubUserId::new(id), name: login.into() }, profile, ends_at_ms })
}

pub(super) async fn within<T>(call: impl Future<Output = Result<T, ApiError>>) -> Result<T, ApiError> {
    match tokio::time::timeout(ASK_WITHIN, call).await {
        Ok(answer) => answer,
        Err(_) => Err(unavailable(format!("GitHub didn't answer within {} s", ASK_WITHIN.as_secs()))),
    }
}

#[derive(Debug)]
pub enum NotRead {
    Limited,
    NoSuchUser,
    Failed(ApiError),
}

pub(super) fn limited_now() -> ApiError {
    unavailable("GitHub is limiting how often the hub calls it; try again in a minute")
}

pub(super) fn not_reached(e: &octocrab::Error) -> ApiError {
    unavailable(format!("couldn't reach GitHub: {}", error_chain(e)))
}

pub(super) fn unavailable(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Unavailable, message)
}
